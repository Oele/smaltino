//! End-to-end tests of the core against a real homeserver, with no user interface involved.
//!
//! They need the lab server (`scripts/lab.sh start`) and run when `SMALTINO_LAB_URL` is set, for
//! example `SMALTINO_LAB_URL=http://localhost:38008 cargo test -p smaltino-core --test lab`.

#![recursion_limit = "256"]

use std::time::Duration;

use matrix_sdk::{
    encryption::verification::SasVerification,
    ruma::{
        UserId,
        api::client::room::create_room::v3::{Request as CreateRoomRequest, RoomPreset},
        events::{InitialStateEvent, room::encryption::RoomEncryptionEventContent},
        serde::Raw,
    },
};
use smaltino_core::{
    AccountState, Announcement, App, Attachment, Device, DeviceTrust, Error, EventBody,
    ExportPeriod, ExportProgress, History, IdentityChange, IdentityReset, Joining, MediaKind,
    Member, Membership, Mention, Notifying, PackUse, Person, Presence, Privacy, RecoveryStatus,
    Role, RoomDetails, RoomList, RoomListFilter, RoomListHandle, RoomSummary, SearchFilter,
    SearchKind, SendState, Session, Shield, SignOutRisk, Standing, Status, StoreConfig, SyncState,
    Tending, ThemeChoice, Thumbnail, TimelineChange, TimelineHandle, TimelineItem, Verification,
    Woken, announcement_for, pictures_for,
};
use tokio::sync::watch;

mod common;
mod other_app;
use common::{
    Passed, Proxy, TIMEOUT, accept_until_comparing, api_create_encrypted_room,
    api_create_public_room, api_create_space, api_login, ask_until_seen, channel, collecting,
    emoji_shown, find, has_text, is_sent, is_trusted, lab_admin, lab_url, register, security,
    sign_in, syncing, text_of, token, verification, wait_for, wait_until_client_knows,
    wait_until_known, wait_until_reachable, wait_while_sending, wait_within,
};
use other_app::another_app;

/// Messages sent to give a room more history than a homeserver puts in one sync response.
const HISTORY: usize = 40;

/// Joins a room over the raw API.
async fn api_join(lab: &str, token: &str, room_id: &str) {
    let response = reqwest::Client::new()
        .post(format!("{lab}/_matrix/client/v3/join/{room_id}"))
        .bearer_auth(token)
        .json(&serde_json::json!({}))
        .send()
        .await
        .expect("lab server reachable");
    assert!(
        response.status().is_success(),
        "join failed: {}",
        response.status()
    );
}

#[tokio::test(flavor = "multi_thread")]
#[allow(clippy::too_many_lines)] // one story, told in order
async fn encrypted_conversation_and_restore() {
    let Some(lab) = lab_url() else { return };
    let dir = tempfile::tempdir().unwrap();
    let store = StoreConfig {
        base: dir.path().to_str().unwrap().to_owned(),
        key: None,
    };
    // Bob's device keeps its store encrypted (as smaltino on Android does), Alice's does not.
    let key: Vec<u8> = (0..32u8)
        .map(|n| n.wrapping_mul(37).wrapping_add(11))
        .collect();
    // And it is below a folder of its own, which is moved further on.
    let bob_store = StoreConfig {
        base: dir.path().join("bob").to_str().unwrap().to_owned(),
        key: Some(key.clone()),
    };
    std::fs::create_dir(&bob_store.base).unwrap();
    let run = common::run();
    let (alice_name, bob_name) = (format!("alice{run}"), format!("bob{run}"));
    let alice_id = register(&lab, &alice_name, "alice-secret-1").await;
    let bob_id = register(&lab, &bob_name, "bob-secret-1").await;

    let alice = App::login(&store, &lab, &alice_name, "alice-secret-1", "core test")
        .await
        .unwrap();
    assert_eq!(alice.user_id(), alice_id.as_str());
    let (on_state, mut alice_state) = channel::<Option<SyncState>>();
    let _state = alice.subscribe_sync_state(Box::new(move |s| on_state(Some(s))));
    let (on_rooms, mut alice_rooms) = channel::<Vec<RoomSummary>>();
    let _alice_rooms = alice.subscribe_rooms(Box::new(move |list| on_rooms(list.rooms)));
    alice.start_sync().await;
    wait_for(&mut alice_state, "alice syncing", |s| {
        (*s == Some(SyncState::Running)).then_some(())
    })
    .await;

    // Alice creates an encrypted room and invites Bob.
    let mut request = CreateRoomRequest::new();
    request.name = Some("Core test".into());
    request.preset = Some(RoomPreset::PrivateChat);
    request.invite = vec![bob_id.clone()];
    let encryption = InitialStateEvent::with_empty_state_key(
        RoomEncryptionEventContent::with_recommended_defaults(),
    );
    request.initial_state = vec![Raw::new(&encryption).unwrap().cast_unchecked()];
    let room_id = alice
        .client()
        .create_room(request)
        .await
        .unwrap()
        .room_id()
        .to_owned();

    // Bob signs in afterwards, so the invitation is in his first sync response; an
    // invitation that arrives mid-sync has its own test below.
    let bob = App::login(&bob_store, &lab, &bob_name, "bob-secret-1", "core test")
        .await
        .unwrap();
    let (on_rooms, mut bob_rooms) = channel::<Vec<RoomSummary>>();
    let _bob_rooms = bob.subscribe_rooms(Box::new(move |list| on_rooms(list.rooms)));
    bob.start_sync().await;
    wait_for(&mut bob_rooms, "bob's invite", |rooms| {
        rooms
            .iter()
            .any(|r| r.id == room_id && r.membership == Membership::Invited)
            .then_some(())
    })
    .await;
    bob.join_room(room_id.as_str()).await.unwrap();
    wait_for(&mut bob_rooms, "bob joined", |rooms| {
        rooms
            .iter()
            .any(|r| r.id == room_id && r.membership == Membership::Joined && r.is_encrypted)
            .then_some(())
    })
    .await;

    // Both open the room; Alice writes, Bob reads it decrypted, and the other way round.
    let (on_items, mut alice_items) = channel::<Vec<TimelineItem>>();
    let alice_timeline = alice
        .open_timeline(room_id.as_str(), on_items)
        .await
        .unwrap();
    let (on_items, mut bob_items) = channel::<Vec<TimelineItem>>();
    let bob_timeline = bob.open_timeline(room_id.as_str(), on_items).await.unwrap();

    // Bob's device is milliseconds old. A message sent before its keys are on the server
    // could never be read on it, so wait for them; a person could not type that fast.
    wait_until_reachable(&lab, &bob).await;
    alice_timeline.send_text("hello from alice").await.unwrap();
    wait_for(&mut bob_items, "alice's message at bob", |i| {
        has_text(i, "hello from alice")
    })
    .await;
    bob_timeline.send_text("hello from bob").await.unwrap();
    wait_for(&mut alice_items, "bob's message at alice", |i| {
        has_text(i, "hello from bob")
    })
    .await;

    // The room list shows the room with the latest message as its preview.
    let summary = wait_for(&mut alice_rooms, "preview in alice's room list", |rooms| {
        rooms
            .iter()
            .find(|r| {
                r.id == room_id
                    && r.latest
                        .as_ref()
                        .is_some_and(|l| l.text == "hello from bob")
            })
            .cloned()
    })
    .await;
    assert_eq!(summary.name, "Core test");
    assert!(summary.is_encrypted);
    assert!(!summary.latest.unwrap().is_own);

    // Bob restarts: same device, same store, opened with its key. The folder his app keeps
    // its files in was moved meanwhile, as iOS moves an app's at every update: the session
    // still says where the store was made, and it is found below where the folder is now.
    // Old messages are still readable, new ones arrive.
    let session = smaltino_core::Session::from_json(&bob.session().to_json()).unwrap();
    assert_eq!(
        session.clone().below(&bob_store.base).store,
        session.store,
        "below the folder it was made in, a store is where it was"
    );
    drop(bob_timeline);
    // (Put away, so that nothing of it writes to the store once the app restored on it has
    // loaded from there: one app on a store at a time, docs/ARCHITECTURE.md.)
    bob.put_away().await.unwrap();
    drop(bob);
    let moved = dir.path().join("bob-moved");
    std::fs::rename(&bob_store.base, &moved).unwrap();
    // Looked for where it was, the store is not there: that fails, and makes no new one
    // (which would bring Bob back with his device's keys gone).
    let gone = App::restore(session.clone(), Some(&key)).await;
    assert!(
        matches!(gone, Err(smaltino_core::Error::StoreGone)),
        "a store that is not there: {:?}",
        gone.err().map(|e| e.to_string())
    );
    assert!(
        !std::path::Path::new(&session.store).exists(),
        "nothing was made where the store was looked for"
    );
    let session = session.below(moved.to_str().unwrap());
    let bob_dir = session.store.clone();
    assert!(
        std::path::Path::new(&bob_dir).is_dir(),
        "bob's store is not below the folder as it was moved: {bob_dir}"
    );
    let bob = App::restore(session, Some(&key)).await.unwrap();
    bob.start_sync().await;
    let (on_rooms, mut bob_rooms) = channel::<Vec<RoomSummary>>();
    let _bob_rooms = bob.subscribe_rooms(Box::new(move |list| on_rooms(list.rooms)));
    wait_for(&mut bob_rooms, "room after restore", |rooms| {
        rooms.iter().any(|r| r.id == room_id).then_some(())
    })
    .await;
    let (on_items, mut bob_items) = channel::<Vec<TimelineItem>>();
    let bob_timeline = bob.open_timeline(room_id.as_str(), on_items).await.unwrap();
    // The sync begun anew brings the room's newest event alone, Bob's own message, and says
    // "limited". The SDK takes that in after a gap and lets go of what it held before it (an
    // answer of the user's own events alone is not taken for one it had seen, as the send
    // queue put those in). A timeline opened before that answer is taken in shows the history
    // from the store and is then emptied down to that message; one opened after it shows that
    // message alone. A view asks for what came before then, and so does this. Which of the
    // two it is depends on how soon the server answers: opened three seconds later, the
    // history was missing on every lab server (28 November 2026).
    let history = |i: &[TimelineItem]| has_text(i, "hello from alice").is_some();
    assert!(
        paginate_until(&bob_timeline, &bob_items, history).await,
        "history after restore: {:#?}",
        *bob_items.borrow()
    );
    alice_timeline.send_text("welcome back").await.unwrap();
    wait_for(&mut bob_items, "new message after restore", |i| {
        has_text(i, "welcome back")
    })
    .await;

    // What is on disk: Alice's store, without a key, holds the conversation as anyone who
    // reads the files sees it; Bob's holds nothing of it that can be read.
    let alice_dir = alice.session().store.clone();
    let started = std::time::Instant::now();
    while !holds(&alice_dir, "hello from bob") {
        assert!(
            started.elapsed() < TIMEOUT,
            "alice's store never held bob's message as it was written"
        );
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    for words in [
        "hello from alice",
        "hello from bob",
        "welcome back",
        "Core test",
    ] {
        assert!(
            !holds(&bob_dir, words),
            "bob's store holds {words:?} unencrypted"
        );
    }
    assert!(
        !holds(&bob_dir, alice_id.as_str()),
        "bob's store holds alice's ID unencrypted"
    );

    bob.logout().await.unwrap();
    alice.logout().await.unwrap();
}

/// Whether any file below `dir` holds `words` as they are written.
fn holds(dir: &str, words: &str) -> bool {
    let words = words.as_bytes();
    let mut left = vec![std::path::PathBuf::from(dir)];
    while let Some(path) = left.pop() {
        if path.is_dir() {
            left.extend(std::fs::read_dir(&path).unwrap().map(|e| e.unwrap().path()));
        } else if let Ok(bytes) = std::fs::read(&path)
            && bytes.windows(words.len()).any(|w| w == words)
        {
            return true;
        }
    }
    false
}

/// How many devices with published keys `app` knows of for `user`.
async fn known_devices(app: &App, user: &UserId) -> usize {
    app.client()
        .encryption()
        .get_user_devices(user)
        .await
        .map_or(0, |d| d.devices().count())
}

/// Waits until `app` knows a device of `user` to encrypt for. A message sent earlier than
/// that is unreadable on the device for good; see the test below.
async fn wait_for_device(app: &App, user: &UserId) {
    let started = std::time::Instant::now();
    while known_devices(app, user).await == 0 {
        assert!(
            started.elapsed() < TIMEOUT,
            "{} never learned of {user}'s device",
            app.user_id()
        );
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    eprintln!(
        "{:>6} ms  {} learns of {user}'s device",
        started.elapsed().as_millis(),
        app.user_id()
    );
}

/// A device that did not exist when a message was sent cannot read that message: nobody
/// could encrypt for it. It must be able to read the next one, which requires the server to
/// tell the sender that the device list of someone in the room has changed.
#[tokio::test(flavor = "multi_thread")]
async fn device_that_appears_later_reads_later_messages() {
    let Some(lab) = lab_url() else { return };
    let dir = tempfile::tempdir().unwrap();
    let store = StoreConfig {
        base: dir.path().to_str().unwrap().to_owned(),
        key: None,
    };
    let run = common::run();
    let (carol_name, dave_name) = (format!("carol{run}"), format!("dave{run}"));
    register(&lab, &carol_name, "carol-secret-1").await;
    let dave_id = register(&lab, &dave_name, "dave-secret-1").await;

    let carol = App::login(&store, &lab, &carol_name, "carol-secret-1", "core test")
        .await
        .unwrap();
    carol.start_sync().await;
    let mut request = CreateRoomRequest::new();
    request.preset = Some(RoomPreset::PrivateChat);
    request.invite = vec![dave_id.clone()];
    let encryption = InitialStateEvent::with_empty_state_key(
        RoomEncryptionEventContent::with_recommended_defaults(),
    );
    request.initial_state = vec![Raw::new(&encryption).unwrap().cast_unchecked()];
    let room_id = carol
        .client()
        .create_room(request)
        .await
        .unwrap()
        .room_id()
        .to_owned();

    // Dave joins through the plain API: he is in the room, but has no device with keys.
    // (Signing in with the client publishes a device's keys at once.)
    let dave_token = api_login(&lab, &dave_name, "dave-secret-1").await;
    api_join(&lab, &dave_token, room_id.as_str()).await;

    let (on_items, mut carol_items) = channel::<Vec<TimelineItem>>();
    let carol_timeline = carol
        .open_timeline(room_id.as_str(), on_items)
        .await
        .unwrap();
    carol_timeline.send_text("before the device").await.unwrap();
    wait_for(&mut carol_items, "first message sent", |i| {
        is_sent(i, "before the device")
    })
    .await;
    assert_eq!(
        known_devices(&carol, &dave_id).await,
        0,
        "dave has no device with keys yet"
    );

    // Dave signs in with the client, which gives him a device with keys; Carol hears of it.
    let dave = App::login(&store, &lab, &dave_name, "dave-secret-1", "core test")
        .await
        .unwrap();
    let (on_rooms, mut dave_rooms) = channel::<Vec<RoomSummary>>();
    let _dave_rooms = dave.subscribe_rooms(Box::new(move |list| on_rooms(list.rooms)));
    dave.start_sync().await;
    wait_for(&mut dave_rooms, "dave's room", |rooms| {
        rooms
            .iter()
            .any(|r| r.id == room_id && r.membership == Membership::Joined)
            .then_some(())
    })
    .await;
    wait_until_reachable(&lab, &dave).await;
    wait_for_device(&carol, &dave_id).await;

    carol_timeline.send_text("after the device").await.unwrap();
    let (on_items, mut dave_items) = channel::<Vec<TimelineItem>>();
    let _dave_timeline = dave
        .open_timeline(room_id.as_str(), on_items)
        .await
        .unwrap();
    wait_for(&mut dave_items, "second message at dave", |i| {
        has_text(i, "after the device")
    })
    .await;
}

/// An invitation sent while the invitee is already syncing shows up at once, not when the
/// long poll happens to time out half a minute later.
#[tokio::test(flavor = "multi_thread")]
async fn invitation_arrives_while_syncing() {
    let Some(lab) = lab_url() else { return };
    let dir = tempfile::tempdir().unwrap();
    let store = StoreConfig {
        base: dir.path().to_str().unwrap().to_owned(),
        key: None,
    };
    let run = common::run();
    let (erin_name, frank_name) = (format!("erin{run}"), format!("frank{run}"));
    register(&lab, &erin_name, "erin-secret-1").await;
    let frank_id = register(&lab, &frank_name, "frank-secret-1").await;

    let erin = App::login(&store, &lab, &erin_name, "erin-secret-1", "core test")
        .await
        .unwrap();
    let frank = App::login(&store, &lab, &frank_name, "frank-secret-1", "core test")
        .await
        .unwrap();
    let (on_state, mut frank_state) = channel::<Option<SyncState>>();
    let _state = frank.subscribe_sync_state(Box::new(move |s| on_state(Some(s))));
    let (on_rooms, mut frank_rooms) = channel::<Vec<RoomSummary>>();
    let _frank_rooms = frank.subscribe_rooms(Box::new(move |list| on_rooms(list.rooms)));
    erin.start_sync().await;
    frank.start_sync().await;
    wait_for(&mut frank_state, "frank syncing", |s| {
        (*s == Some(SyncState::Running)).then_some(())
    })
    .await;
    // Let Frank's sync settle into waiting for news.
    tokio::time::sleep(Duration::from_secs(2)).await;

    let mut request = CreateRoomRequest::new();
    request.name = Some("Prompt invitation".into());
    request.invite = vec![frank_id];
    let room_id = erin
        .client()
        .create_room(request)
        .await
        .unwrap()
        .room_id()
        .to_owned();
    let started = std::time::Instant::now();
    wait_for(&mut frank_rooms, "frank's invitation", |rooms| {
        rooms
            .iter()
            .any(|r| r.id == room_id && r.membership == Membership::Invited)
            .then_some(())
    })
    .await;
    let waited = started.elapsed();
    assert!(
        waited < Duration::from_secs(5),
        "the invitation took {waited:?}: the server did not wake the waiting sync"
    );
}

/// The room and the invitation exist before either person signs in on the device under
/// test, as when someone installs the client to answer an invitation. The first message
/// must be readable.
#[tokio::test(flavor = "multi_thread")]
async fn first_message_in_a_room_that_predates_both_devices() {
    let Some(lab) = lab_url() else { return };
    let dir = tempfile::tempdir().unwrap();
    let store = StoreConfig {
        base: dir.path().to_str().unwrap().to_owned(),
        key: None,
    };
    let run = common::run();
    let (gina_name, hugo_name) = (format!("gina{run}"), format!("hugo{run}"));
    register(&lab, &gina_name, "gina-secret-1").await;
    let hugo_id = register(&lab, &hugo_name, "hugo-secret-1").await;
    let token = api_login(&lab, &gina_name, "gina-secret-1").await;
    let room_id = api_create_encrypted_room(&lab, &token, "Predates both", &hugo_id).await;

    let gina = App::login(&store, &lab, &gina_name, "gina-secret-1", "core test")
        .await
        .unwrap();
    let (on_rooms, mut gina_rooms) = channel::<Vec<RoomSummary>>();
    let _gina_rooms = gina.subscribe_rooms(Box::new(move |list| on_rooms(list.rooms)));
    gina.start_sync().await;
    wait_for(&mut gina_rooms, "gina's room", |rooms| {
        rooms.iter().any(|r| r.id == room_id).then_some(())
    })
    .await;

    let hugo = App::login(&store, &lab, &hugo_name, "hugo-secret-1", "core test")
        .await
        .unwrap();
    let (on_rooms, mut hugo_rooms) = channel::<Vec<RoomSummary>>();
    let _hugo_rooms = hugo.subscribe_rooms(Box::new(move |list| on_rooms(list.rooms)));
    hugo.start_sync().await;
    wait_for(&mut hugo_rooms, "hugo's invitation", |rooms| {
        rooms
            .iter()
            .any(|r| r.id == room_id && r.membership == Membership::Invited)
            .then_some(())
    })
    .await;
    hugo.join_room(&room_id).await.unwrap();
    wait_for(&mut hugo_rooms, "hugo joined", |rooms| {
        rooms
            .iter()
            .any(|r| r.id == room_id && r.membership == Membership::Joined)
            .then_some(())
    })
    .await;
    wait_until_reachable(&lab, &hugo).await;

    let (on_items, mut gina_items) = channel::<Vec<TimelineItem>>();
    let gina_timeline = gina.open_timeline(&room_id, on_items).await.unwrap();
    wait_for(&mut gina_items, "hugo's join in gina's timeline", |items| {
        items
            .iter()
            .any(|i| matches!(i, TimelineItem::Event { body: EventBody::Membership { user_id, .. }, sender, .. } if user_id == hugo_id.as_str() && sender == hugo_id.as_str()))
            .then_some(())
    })
    .await;
    gina_timeline.send_text("first words").await.unwrap();

    let (on_items, mut hugo_items) = channel::<Vec<TimelineItem>>();
    let _hugo_timeline = hugo.open_timeline(&room_id, on_items).await.unwrap();
    wait_for(&mut hugo_items, "gina's first message at hugo", |i| {
        has_text(i, "first words")
    })
    .await;
}

/// How long the first words after a join may take to be sent and read: seconds, where
/// waiting for the encryption sync's long poll took thirty.
const FIRST_WORDS: Duration = Duration::from_secs(10);

/// Someone who joins an encrypted room and writes at once is read. Invited or not, their
/// device knows the others' devices within seconds, and what the others write the moment
/// they are in reaches them without a warning that it came from a device theirs does not
/// know. Until 2026-12-02 the joining device learned the others' devices only when its
/// encryption sync next came back: on Synapse, whose long poll ends after thirty seconds,
/// that was thirty seconds later in every run, unless someone wrote in between. And an
/// invitation accepted the moment it showed was accepted before the device could tell who
/// had sent it, so that their devices were not fetched before the join either.
#[tokio::test(flavor = "multi_thread")]
#[allow(clippy::too_many_lines)] // one story, told in order
async fn the_first_words_after_a_join_are_read_and_trusted() {
    let Some(lab) = lab_url() else { return };
    let dir = tempfile::tempdir().unwrap();
    let store = StoreConfig {
        base: dir.path().to_str().unwrap().to_owned(),
        key: None,
    };
    let run = common::run();
    let (anouk_name, daan_name, femke_name, lotte_name) = (
        format!("anouk{run}"),
        format!("daan{run}"),
        format!("femke{run}"),
        format!("lotte{run}"),
    );
    register(&lab, &anouk_name, "anouk-secret-1").await;
    let daan_id = register(&lab, &daan_name, "daan-secret-1").await;
    register(&lab, &femke_name, "femke-secret-1").await;
    register(&lab, &lotte_name, "lotte-secret-1").await;
    let (anouk, _anouk_sub, _anouk_rooms) =
        syncing(&store, &lab, &anouk_name, "anouk-secret-1").await;
    let (daan, _daan_sub, mut daan_rooms) =
        syncing(&store, &lab, &daan_name, "daan-secret-1").await;
    let (femke, _femke_sub, _femke_rooms) =
        syncing(&store, &lab, &femke_name, "femke-secret-1").await;
    let (lotte, _lotte_sub, _lotte_rooms) =
        syncing(&store, &lab, &lotte_name, "lotte-secret-1").await;
    // Every device verified by its owner: a shield can then only say that the device is
    // not known.
    for (app, what) in [
        (&anouk, "anouk's device verified"),
        (&daan, "daan's device verified"),
        (&femke, "femke's device verified"),
        (&lotte, "lotte's device verified"),
    ] {
        let (_sub, mut trust) = security(app);
        wait_for(&mut trust, what, is_trusted).await;
    }

    // Daan writes the moment he is in, and Anouk reads it.
    let room = anouk
        .create_room(Some("Potluck"), &[daan_id.to_string()], true, None)
        .await
        .unwrap();
    wait_for(&mut daan_rooms, "anouk's invitation", |rooms| {
        find(rooms, &room).map(|_| ())
    })
    .await;
    daan.join_room(&room).await.unwrap();
    let (on_items, mut daan_items) = channel::<Vec<TimelineItem>>();
    let daan_timeline = daan.open_timeline(&room, on_items).await.unwrap();
    let (on_items, mut anouk_items) = channel::<Vec<TimelineItem>>();
    let _anouk_timeline = anouk.open_timeline(&room, on_items).await.unwrap();
    daan_timeline.send_text("I bring the soup").await.unwrap();
    wait_within(
        FIRST_WORDS,
        &mut daan_items,
        "daan's first words sent",
        |items| is_sent(items, "I bring the soup"),
    )
    .await;
    wait_within(
        FIRST_WORDS,
        &mut anouk_items,
        "daan's first words read by anouk",
        |items| has_text(items, "I bring the soup"),
    )
    .await;

    // Femke writes the moment Daan has accepted her invitation.
    let room = femke
        .create_room(Some("Choir"), &[daan_id.to_string()], true, None)
        .await
        .unwrap();
    wait_for(&mut daan_rooms, "femke's invitation", |rooms| {
        find(rooms, &room).map(|_| ())
    })
    .await;
    daan.join_room(&room).await.unwrap();
    first_words_reach_the_joiner(&femke, &daan, &room, "rehearsal at eight").await;

    // Lotte's room is open to all, and Daan comes in without an invitation.
    let body = serde_json::json!({
        "name": "Open studio", "preset": "public_chat",
        "initial_state": [{
            "type": "m.room.encryption", "state_key": "",
            "content": { "algorithm": "m.megolm.v1.aes-sha2" },
        }],
    });
    let created: serde_json::Value = reqwest::Client::new()
        .post(format!("{lab}/_matrix/client/v3/createRoom"))
        .bearer_auth(token(&lotte))
        .json(&body)
        .send()
        .await
        .expect("lab server reachable")
        .json()
        .await
        .expect("a JSON response");
    let room = created["room_id"].as_str().expect("a room ID").to_owned();
    daan.join(&room).await.unwrap();
    first_words_reach_the_joiner(&lotte, &daan, &room, "the kiln is free").await;
}

/// The moment `joiner` is in `room`, before either has said a word there: the joiner's
/// device knows the writer's soon, as a request to verify from them needs (the joiner's own
/// first message would have their device look it up on the way, and the writer's would
/// bring it along). Then `writer` writes `text`, and the joiner reads it soon, without a
/// shield.
async fn first_words_reach_the_joiner(writer: &App, joiner: &App, room: &str, text: &str) {
    tokio::time::timeout(FIRST_WORDS, wait_until_known(joiner, writer))
        .await
        .unwrap_or_else(|_| {
            panic!(
                "{} did not know the device of {} within {FIRST_WORDS:?} of joining",
                joiner.user_id(),
                writer.user_id()
            )
        });
    let (on_items, mut joiner_items) = channel::<Vec<TimelineItem>>();
    let _joiner_timeline = joiner.open_timeline(room, on_items).await.unwrap();
    let (on_items, mut writer_items) = channel::<Vec<TimelineItem>>();
    let writer_timeline = writer.open_timeline(room, on_items).await.unwrap();
    // The writer shares the message's key with those their device has in the room: one
    // who came without an invitation only once the join has reached it.
    let has_joined = |items: &Vec<TimelineItem>| {
        items
            .iter()
            .any(|item| {
                matches!(item, TimelineItem::Event { body: EventBody::Membership { user_id, .. }, .. }
                    if user_id == joiner.user_id())
            })
            .then_some(())
    };
    wait_for(&mut writer_items, "the join at the writer", has_joined).await;
    writer_timeline.send_text(text).await.unwrap();
    let first = wait_within(
        FIRST_WORDS,
        &mut joiner_items,
        &format!("\"{text}\" read by the one who joined"),
        |items| {
            items.iter().find_map(|item| match item {
                TimelineItem::Event { shield, .. } if text_of(item) == Some(text) => Some(*shield),
                _ => None,
            })
        },
    )
    .await;
    eprintln!("          shown first with the shield {first:?}");
    wait_within(
        FIRST_WORDS,
        &mut joiner_items,
        &format!("\"{text}\" without a shield"),
        |items| marked(items, text, None).then_some(()),
    )
    .await;
}

/// How soon those in a room are to know the device of someone who has just come in: seconds,
/// where waiting for the encryption sync's long poll took thirty.
const NEWCOMER_KNOWN: Duration = Duration::from_secs(10);

/// Those in an encrypted room know the device of someone who joins it within seconds,
/// invited or not, so that a request to verify from them is heard and their first words
/// carry no warning of a device unknown. Until 2026-12-02 the device of someone who came in
/// without an invitation was often known only half a minute later: the server says with the
/// join that the two now share a room, on the encryption sync, which the SDK passed over
/// for one it did not follow yet when the join itself came on the other connection, the
/// room list's, a moment later. It follows them from then on, but asks for their devices
/// only with the encryption sync's next request, which goes out when its long poll ends.
#[tokio::test(flavor = "multi_thread")]
async fn those_in_a_room_know_the_device_of_someone_who_joins_within_seconds() {
    let Some(lab) = lab_url() else { return };
    let dir = tempfile::tempdir().unwrap();
    let store = StoreConfig {
        base: dir.path().to_str().unwrap().to_owned(),
        key: None,
    };
    let run = common::run();
    // Names no other test registers in the same run.
    let (brecht_name, pim_name) = (format!("brecht{run}"), format!("pim{run}"));
    register(&lab, &brecht_name, "brecht-secret-1").await;
    let pim_id = register(&lab, &pim_name, "pim-secret-1").await;
    let (brecht, _brecht_sub, _brecht_rooms) =
        syncing(&store, &lab, &brecht_name, "brecht-secret-1").await;
    let (pim, _pim_sub, mut pim_rooms) = syncing(&store, &lab, &pim_name, "pim-secret-1").await;
    wait_until_reachable(&lab, &pim).await;

    // Brecht invites Pim, and knows his device soon after he has accepted.
    let room = brecht
        .create_room(Some("Darkroom"), &[pim_id.to_string()], true, None)
        .await
        .unwrap();
    wait_for(&mut pim_rooms, "brecht's invitation", |rooms| {
        find(rooms, &room).map(|_| ())
    })
    .await;
    pim.join_room(&room).await.unwrap();
    known_soon(&brecht, &pim).await;

    // Brecht's next room is open to all. Three people come in one after another without an
    // invitation, and he knows each one's device soon after they are in. (Which of the
    // two connections brings the join first varies from one join to the next.)
    let body = serde_json::json!({
        "name": "Open darkroom", "preset": "public_chat",
        "initial_state": [{
            "type": "m.room.encryption", "state_key": "",
            "content": { "algorithm": "m.megolm.v1.aes-sha2" },
        }],
    });
    let created: serde_json::Value = reqwest::Client::new()
        .post(format!("{lab}/_matrix/client/v3/createRoom"))
        .bearer_auth(token(&brecht))
        .json(&body)
        .send()
        .await
        .expect("lab server reachable")
        .json()
        .await
        .expect("a JSON response");
    let room = created["room_id"].as_str().expect("a room ID").to_owned();
    for name in ["ruud", "tijs", "wiebe"] {
        let name = format!("{name}{run}");
        let password = format!("{name}-secret-1");
        register(&lab, &name, &password).await;
        let (newcomer, _sub, _rooms) = syncing(&store, &lab, &name, &password).await;
        wait_until_reachable(&lab, &newcomer).await;
        newcomer.join(&room).await.unwrap();
        known_soon(&brecht, &newcomer).await;
    }
}

/// Waits until `app` knows the device of `newcomer`, who has just joined a room of theirs;
/// fails if that takes longer than [`NEWCOMER_KNOWN`].
async fn known_soon(app: &App, newcomer: &App) {
    tokio::time::timeout(NEWCOMER_KNOWN, wait_until_known(app, newcomer))
        .await
        .unwrap_or_else(|_| {
            panic!(
                "{} did not know the device of {} within {NEWCOMER_KNOWN:?} of their join",
                app.user_id(),
                newcomer.user_id()
            )
        });
}

/// Starting a direct chat, creating a room, inviting, declining and leaving, as each of the
/// people involved sees it.
#[tokio::test(flavor = "multi_thread")]
#[allow(clippy::too_many_lines)] // one story, told in order
async fn rooms_and_people() {
    let Some(lab) = lab_url() else { return };
    let dir = tempfile::tempdir().unwrap();
    let store = StoreConfig {
        base: dir.path().to_str().unwrap().to_owned(),
        key: None,
    };
    let run = common::run();
    let (ivy_name, jack_name, kim_name) = (
        format!("ivy{run}"),
        format!("jack{run}"),
        format!("kim{run}"),
    );
    let ivy_id = register(&lab, &ivy_name, "ivy-secret-1").await;
    let jack_id = register(&lab, &jack_name, "jack-secret-1").await;
    let kim_id = register(&lab, &kim_name, "kim-secret-1").await;
    let (ivy, _ivy_sub, mut ivy_rooms) = syncing(&store, &lab, &ivy_name, "ivy-secret-1").await;
    let (jack, _jack_sub, mut jack_rooms) =
        syncing(&store, &lab, &jack_name, "jack-secret-1").await;
    let (kim, _kim_sub, mut kim_rooms) = syncing(&store, &lab, &kim_name, "kim-secret-1").await;

    // Looking someone up by their full ID.
    let found = ivy
        .find_person(jack_id.as_str())
        .await
        .unwrap()
        .expect("jack exists");
    assert_eq!(found.user_id, jack_id.as_str());
    let nobody = format!("@nobody{run}:{}", jack_id.server_name());
    assert_eq!(ivy.find_person(&nobody).await.unwrap(), None);
    assert!(ivy.find_person("not an id").await.is_err());

    // A direct chat: Jack is invited, sees who by, and accepts.
    let dm = ivy.start_direct_chat(jack_id.as_str()).await.unwrap();
    wait_for(
        &mut jack_rooms,
        "jack's invitation to the direct chat",
        |rooms| {
            find(rooms, &dm)
                .filter(|r| r.membership == Membership::Invited && r.is_direct)
                .and_then(|r| r.inviter.as_ref())
                .filter(|inviter| inviter.user_id == ivy_id.as_str())
                .map(|_| ())
        },
    )
    .await;
    jack.join_room(&dm).await.unwrap();
    // A conversation of two for him too, with her, once joined: listed among his account's,
    // whether the SDK's join did that or the core had to.
    wait_for(
        &mut jack_rooms,
        "the direct chat, at jack, with ivy",
        |rooms| {
            find(rooms, &dm)
                .filter(|r| r.membership == Membership::Joined && r.is_direct)
                .filter(|r| r.direct_with.as_deref() == Some(ivy_id.as_str()))
                .map(|_| ())
        },
    )
    .await;
    wait_for(&mut ivy_rooms, "the direct chat with both in it", |rooms| {
        find(rooms, &dm)
            .filter(|r| r.is_direct && r.is_encrypted && r.member_count == 2)
            .map(|_| ())
    })
    .await;
    // Asking again gives the same room instead of a second one.
    assert_eq!(ivy.start_direct_chat(jack_id.as_str()).await.unwrap(), dm);

    // A room with two invitations: Kim declines, Jack accepts.
    let invited = [jack_id.to_string(), kim_id.to_string()];
    let room = ivy
        .create_room(Some("Plans"), &invited, true, None)
        .await
        .unwrap();
    wait_for(&mut kim_rooms, "kim's invitation", |rooms| {
        find(rooms, &room)
            .filter(|r| r.membership == Membership::Invited)
            .map(|_| ())
    })
    .await;
    kim.leave_room(&room).await.unwrap();
    wait_for(
        &mut kim_rooms,
        "the declined invitation to disappear",
        |rooms| find(rooms, &room).is_none().then_some(()),
    )
    .await;
    wait_for(&mut jack_rooms, "jack's invitation to the room", |rooms| {
        find(rooms, &room)
            .filter(|r| r.membership == Membership::Invited && r.name == "Plans")
            .map(|_| ())
    })
    .await;
    jack.join_room(&room).await.unwrap();
    wait_for(&mut ivy_rooms, "jack in the room", |rooms| {
        find(rooms, &room)
            .filter(|r| r.member_count == 2)
            .map(|_| ())
    })
    .await;

    // Inviting someone later; this time Kim accepts. By then the room holds more history
    // than one sync response carries, so its beginning is only reachable by scrolling back.
    let (on_items, mut ivy_items) = channel::<Vec<TimelineItem>>();
    let ivy_timeline = ivy.open_timeline(&room, on_items).await.unwrap();
    for n in 1..=HISTORY {
        ivy_timeline
            .send_text(&format!("history {n}"))
            .await
            .unwrap();
    }
    let last = format!("history {HISTORY}");
    wait_while_sending(
        &mut ivy_items,
        "ivy's messages to reach the server",
        |items| {
            items
                .iter()
                .any(|i| {
                    matches!(
                        i,
                        TimelineItem::Event {
                            event_id: Some(_),
                            ..
                        }
                    ) && text_of(i) == Some(&last)
                })
                .then_some(())
        },
    )
    .await;
    ivy.invite(&room, kim_id.as_str()).await.unwrap();
    wait_for(&mut kim_rooms, "kim's second invitation", |rooms| {
        find(rooms, &room)
            .filter(|r| r.membership == Membership::Invited)
            .map(|_| ())
    })
    .await;
    kim.join_room(&room).await.unwrap();
    wait_for(&mut ivy_rooms, "three people in the room", |rooms| {
        find(rooms, &room)
            .filter(|r| r.member_count == 3)
            .map(|_| ())
    })
    .await;

    // The room Kim declined at first now works like any other for her: she can write in it
    // and scroll back to what happened before she came in. She cannot read the messages
    // from before her invitation, but she does see that Jack joined before them.
    // Her own client has to have seen the join before it lets her write: asked at once,
    // it can still hold the room as an invitation and refuse.
    wait_for(&mut kim_rooms, "kim's client to know she joined", |rooms| {
        find(rooms, &room)
            .filter(|r| r.membership == Membership::Joined)
            .map(|_| ())
    })
    .await;
    let (on_items, mut kim_items) = channel::<Vec<TimelineItem>>();
    let kim_timeline = kim.open_timeline(&room, on_items).await.unwrap();
    kim_timeline.send_text("made it after all").await.unwrap();
    wait_for(&mut ivy_items, "kim's message at ivy", |i| {
        has_text(i, "made it after all")
    })
    .await;
    for _ in 0..10 {
        if kim_timeline.paginate_backwards(20).await.unwrap() {
            break;
        }
    }
    wait_for(&mut kim_items, "jack's earlier join in kim's timeline", |items| {
        items
            .iter()
            .any(|i| matches!(i, TimelineItem::Event { body: EventBody::Membership { user_id, .. }, sender, .. } if user_id == jack_id.as_str() && sender == jack_id.as_str()))
            .then_some(())
    })
    .await;

    // Leaving: the room goes from Jack's list and the others see one person fewer.
    jack.leave_room(&room).await.unwrap();
    wait_for(&mut jack_rooms, "the room to leave jack's list", |rooms| {
        find(rooms, &room).is_none().then_some(())
    })
    .await;
    wait_for(&mut ivy_rooms, "two people left in the room", |rooms| {
        find(rooms, &room)
            .filter(|r| r.member_count == 2)
            .map(|_| ())
    })
    .await;

    // The user directory finds someone Ivy shares a room with; servers index it in the
    // background, so give it a moment.
    let started = std::time::Instant::now();
    loop {
        let people = ivy.search_people(&kim_name, 10).await.unwrap();
        if people.iter().any(|p| p.user_id == kim_id.as_str()) {
            break;
        }
        assert!(
            started.elapsed() < TIMEOUT,
            "the user directory never listed kim"
        );
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
    eprintln!(
        "{:>6} ms  kim appears in the user directory",
        started.elapsed().as_millis()
    );
}

/// A second device of the same account starts out unverified and cannot read what was said
/// before it existed. The recovery key makes it verified and brings the history back from
/// the backup.
#[tokio::test(flavor = "multi_thread")]
#[allow(clippy::too_many_lines)] // one story, told in order
async fn recovery_key_brings_trust_and_history_to_a_new_device() {
    let Some(lab) = lab_url() else { return };
    let dir = tempfile::tempdir().unwrap();
    let store = StoreConfig {
        base: dir.path().to_str().unwrap().to_owned(),
        key: None,
    };
    let run = common::run();
    let (lena_name, milo_name) = (format!("lena{run}"), format!("milo{run}"));
    register(&lab, &lena_name, "lena-secret-1").await;
    let milo_id = register(&lab, &milo_name, "milo-secret-1").await;
    let (lena, _lena_sub, mut lena_rooms) =
        syncing(&store, &lab, &lena_name, "lena-secret-1").await;
    let (milo, _milo_sub, mut milo_rooms) =
        syncing(&store, &lab, &milo_name, "milo-secret-1").await;

    // The first device of a new account vouches for itself. Nothing is recoverable yet.
    let (_lena_security_sub, mut lena_security) = security(&lena);
    wait_for(
        &mut lena_security,
        "lena's first device verified, no recovery yet",
        |s| {
            s.as_ref()
                .filter(|s| {
                    s.device == DeviceTrust::Verified && s.recovery == RecoveryStatus::Disabled
                })
                .map(|_| ())
        },
    )
    .await;
    let key = lena.new_recovery_key().await.unwrap();
    wait_for(
        &mut lena_security,
        "recovery on and keys being backed up",
        |s| {
            s.as_ref()
                .filter(|s| s.recovery == RecoveryStatus::Enabled && s.backing_up)
                .map(|_| ())
        },
    )
    .await;

    // A conversation from before the second device existed.
    let room = lena
        .create_room(Some("Before"), &[milo_id.to_string()], true, None)
        .await
        .unwrap();
    wait_for(&mut milo_rooms, "milo's invitation", |rooms| {
        find(rooms, &room)
            .filter(|r| r.membership == Membership::Invited)
            .map(|_| ())
    })
    .await;
    milo.join_room(&room).await.unwrap();
    wait_for(&mut lena_rooms, "milo in the room", |rooms| {
        find(rooms, &room)
            .filter(|r| r.member_count == 2)
            .map(|_| ())
    })
    .await;
    wait_until_reachable(&lab, &milo).await;
    let (on_items, _lena_items) = channel::<Vec<TimelineItem>>();
    let lena_timeline = lena.open_timeline(&room, on_items).await.unwrap();
    lena_timeline
        .send_text("written before the second device")
        .await
        .unwrap();
    let (on_items, mut milo_items) = channel::<Vec<TimelineItem>>();
    let _milo_timeline = milo.open_timeline(&room, on_items).await.unwrap();
    wait_for(&mut milo_items, "the message at milo", |i| {
        has_text(i, "written before the second device")
    })
    .await;
    // The first device goes away for good, at once. The key to its message must not go
    // with it: from here on the backup is the only place Lena can get it from.
    lena.logout().await.unwrap();

    // The second device: not vouched for, and the old message is closed to it.
    let (phone, _phone_sub, mut phone_rooms) =
        syncing(&store, &lab, &lena_name, "lena-secret-1").await;
    let (_phone_security_sub, mut phone_security) = security(&phone);
    wait_for(
        &mut phone_security,
        "the second device unverified, recovery incomplete",
        |s| {
            s.as_ref()
                .filter(|s| {
                    s.device == DeviceTrust::Unverified && s.recovery == RecoveryStatus::Incomplete
                })
                .map(|_| ())
        },
    )
    .await;
    wait_for(&mut phone_rooms, "the room on the second device", |rooms| {
        find(rooms, &room).map(|_| ())
    })
    .await;
    let (on_items, mut phone_items) = channel::<Vec<TimelineItem>>();
    let _phone_timeline = phone.open_timeline(&room, on_items).await.unwrap();
    wait_for(&mut phone_items, "the old message, unreadable", |items| {
        items
            .iter()
            .any(|i| {
                matches!(
                    i,
                    TimelineItem::Event {
                        body: EventBody::UnableToDecrypt,
                        ..
                    }
                )
            })
            .then_some(())
    })
    .await;

    // Something that is not the key is refused, and says so.
    let refused = phone.recover("not the recovery key").await;
    assert!(
        matches!(refused, Err(smaltino_core::Error::WrongRecoveryKey)),
        "{refused:?}"
    );

    phone.recover(&format!("  {key}\n")).await.unwrap();
    wait_for(
        &mut phone_security,
        "the second device verified and backing up",
        |s| {
            s.as_ref()
                .filter(|s| {
                    s.device == DeviceTrust::Verified
                        && s.recovery == RecoveryStatus::Enabled
                        && s.backing_up
                })
                .map(|_| ())
        },
    )
    .await;
    wait_for(
        &mut phone_items,
        "the old message, readable from the backup",
        |i| has_text(i, "written before the second device"),
    )
    .await;
}

/// Before a sign-out the app asks according to what it would cost: nothing while no
/// conversation is encrypted; the strongest warning on the account's only device without
/// recovery; a lighter one while another device can still read; and, once there is a
/// recovery key, whether the user has it, which is checked without being used.
#[tokio::test(flavor = "multi_thread")]
#[allow(clippy::too_many_lines)] // one story, told in order
async fn signing_out_says_what_would_be_lost() {
    let Some(lab) = lab_url() else { return };
    let dir = tempfile::tempdir().unwrap();
    let store = StoreConfig {
        base: dir.path().to_str().unwrap().to_owned(),
        key: None,
    };
    let run = common::run();
    let (name, other_name) = (format!("tove{run}"), format!("ulla{run}"));
    register(&lab, &name, "tove-secret-1").await;
    register(&lab, &other_name, "ulla-secret-1").await;
    let (first, _first_sub, mut first_rooms) = syncing(&store, &lab, &name, "tove-secret-1").await;
    let (_first_security_sub, mut first_security) = security(&first);
    wait_for(
        &mut first_security,
        "the first device verified, no recovery yet",
        |s| {
            s.as_ref()
                .filter(|s| {
                    s.device == DeviceTrust::Verified && s.recovery == RecoveryStatus::Disabled
                })
                .map(|_| ())
        },
    )
    .await;

    // A conversation that is not encrypted holds nothing that needs this device's keys.
    let open = first
        .create_room(Some("Open"), &[], false, None)
        .await
        .unwrap();
    wait_for(&mut first_rooms, "the open room", |rooms| {
        find(rooms, &open).map(|_| ())
    })
    .await;
    // (Until a sync has brought its state, whether it is encrypted is not known, and it
    // counts as encrypted.)
    let started = std::time::Instant::now();
    loop {
        let risk = first.sign_out_risk().await;
        if risk == SignOutRisk::NothingEncrypted {
            break;
        }
        assert!(
            started.elapsed() < TIMEOUT,
            "still {risk:?} with an open room only"
        );
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    eprintln!(
        "{:>6} ms  nothing encrypted to lose",
        started.elapsed().as_millis()
    );

    // An encrypted one, on the account's only device, with no recovery: all is lost.
    let closed = first
        .create_room(Some("Closed"), &[], true, None)
        .await
        .unwrap();
    wait_for(&mut first_rooms, "the encrypted room", |rooms| {
        find(rooms, &closed).map(|_| ())
    })
    .await;
    assert_eq!(first.sign_out_risk().await, SignOutRisk::LastDevice);

    // A second device of the account: the messages stay readable there.
    let (second, _second_sub, mut second_rooms) =
        syncing(&store, &lab, &name, "tove-secret-1").await;
    wait_until_known(&first, &second).await;
    assert_eq!(first.sign_out_risk().await, SignOutRisk::OtherDevices);

    // With a recovery key the user is asked whether they have it, and it can be checked.
    let key = first.new_recovery_key().await.unwrap();
    wait_for(&mut first_security, "recovery on", |s| {
        s.as_ref()
            .filter(|s| s.recovery == RecoveryStatus::Enabled)
            .map(|_| ())
    })
    .await;
    assert_eq!(first.sign_out_risk().await, SignOutRisk::KeyNeeded);
    assert!(first.check_recovery_key(&key).await.unwrap());
    assert!(
        first
            .check_recovery_key(&format!("  {key}\n"))
            .await
            .unwrap(),
        "whitespace around the key is no matter"
    );
    // A key mistyped, something that is no key at all, and another account's key.
    let last = key.chars().last().unwrap();
    let mistyped = format!(
        "{}{}",
        &key[..key.len() - last.len_utf8()],
        if last == 'a' { 'b' } else { 'a' }
    );
    assert!(!first.check_recovery_key(&mistyped).await.unwrap());
    assert!(!first.check_recovery_key("not a key at all").await.unwrap());
    let (other, _other_sub, _other_rooms) =
        syncing(&store, &lab, &other_name, "ulla-secret-1").await;
    let other_key = other.new_recovery_key().await.unwrap();
    assert!(!first.check_recovery_key(&other_key).await.unwrap());

    // The second device has not been given the secrets: the key is asked for all the same,
    // and checking it changes nothing there.
    let (_second_security_sub, mut second_security) = security(&second);
    wait_for(
        &mut second_security,
        "the second device unverified, recovery incomplete",
        |s| {
            s.as_ref()
                .filter(|s| {
                    s.device == DeviceTrust::Unverified && s.recovery == RecoveryStatus::Incomplete
                })
                .map(|_| ())
        },
    )
    .await;
    wait_for(&mut second_rooms, "the encrypted room there", |rooms| {
        find(rooms, &closed).map(|_| ())
    })
    .await;
    assert_eq!(second.sign_out_risk().await, SignOutRisk::KeyNeeded);
    assert!(second.check_recovery_key(&key).await.unwrap());
    assert!(!second.check_recovery_key(&mistyped).await.unwrap());
    tokio::time::sleep(Duration::from_secs(1)).await;
    assert_eq!(
        second_security
            .borrow()
            .as_ref()
            .map(|s| (s.device, s.recovery)),
        Some((DeviceTrust::Unverified, RecoveryStatus::Incomplete)),
        "checking the key used it"
    );
}

/// When nothing is left to prove the identity with (the recovery key lost, no device that
/// holds it at hand), a new device gives the account a new identity: the new device is
/// verified by it, the old recovery is gone and a new key can be made, and a device of the
/// old identity is no longer vouched for.
#[tokio::test(flavor = "multi_thread")]
async fn an_identity_is_started_over_when_nothing_is_left_to_prove_it() {
    let Some(lab) = lab_url() else { return };
    let dir = tempfile::tempdir().unwrap();
    let store = StoreConfig {
        base: dir.path().to_str().unwrap().to_owned(),
        key: None,
    };
    let name = format!("ines{}", common::run());
    register(&lab, &name, "ines-secret-1").await;
    let (old, _old_sub, _old_rooms) = syncing(&store, &lab, &name, "ines-secret-1").await;
    let (_old_security_sub, mut old_security) = security(&old);
    wait_for(&mut old_security, "the first device verified", |s| {
        s.as_ref()
            .filter(|s| s.device == DeviceTrust::Verified && s.recovery == RecoveryStatus::Disabled)
            .map(|_| ())
    })
    .await;
    // A recovery key that will be lost.
    old.new_recovery_key().await.unwrap();
    wait_for(&mut old_security, "recovery on", |s| {
        s.as_ref()
            .filter(|s| s.recovery == RecoveryStatus::Enabled)
            .map(|_| ())
    })
    .await;

    // A new device, with neither the key nor the old device to hand.
    let (new, _new_sub, _new_rooms) = syncing(&store, &lab, &name, "ines-secret-1").await;
    let (_new_security_sub, mut new_security) = security(&new);
    wait_for(&mut new_security, "the new device unverified", |s| {
        s.as_ref()
            .filter(|s| {
                s.device == DeviceTrust::Unverified && s.recovery == RecoveryStatus::Incomplete
            })
            .map(|_| ())
    })
    .await;
    // Nothing waits to be confirmed yet.
    let early = new.confirm_identity_reset(None).await;
    assert!(
        matches!(early, Err(smaltino_core::Error::NoIdentityReset)),
        "{early:?}"
    );
    match new.reset_identity().await.unwrap() {
        IdentityReset::Done => {}
        IdentityReset::Password => {
            // A wrong password is refused, and the reset waits for the right one.
            let wrong = new
                .confirm_identity_reset(Some("not the password".to_owned()))
                .await;
            assert!(
                matches!(wrong, Err(smaltino_core::Error::WrongPassword)),
                "{wrong:?}"
            );
            new.confirm_identity_reset(Some("ines-secret-1".to_owned()))
                .await
                .unwrap();
        }
        IdentityReset::Approval { url } => {
            panic!("the lab signs in with passwords, yet asks for approval at {url}")
        }
    }
    wait_for(
        &mut new_security,
        "the new device verified, no recovery",
        |s| {
            s.as_ref()
                .filter(|s| {
                    s.device == DeviceTrust::Verified && s.recovery == RecoveryStatus::Disabled
                })
                .map(|_| ())
        },
    )
    .await;
    new.new_recovery_key().await.unwrap();
    wait_for(&mut new_security, "a new recovery key", |s| {
        s.as_ref()
            .filter(|s| s.recovery == RecoveryStatus::Enabled && s.backing_up)
            .map(|_| ())
    })
    .await;
    // The device of the old identity is vouched for by nobody now.
    wait_for(
        &mut old_security,
        "the old device no longer verified",
        |s| {
            s.as_ref()
                .filter(|s| s.device == DeviceTrust::Unverified)
                .map(|_| ())
        },
    )
    .await;
}

/// A reset of the identity given up where the server asks for the password changes nothing:
/// the backup of message keys and the recovery key stay as they were, so the key, found after
/// all, still makes the device verified and brings the history back. (Until
/// matrix-org/matrix-rust-sdk#7551, in matrix-sdk 0.21, the SDK deleted the backup and switched
/// recovery off before it asked.)
#[tokio::test(flavor = "multi_thread")]
#[allow(clippy::too_many_lines)] // one story, told in order
async fn an_identity_reset_given_up_at_the_password_keeps_the_backup() {
    let Some(lab) = lab_url() else { return };
    let dir = tempfile::tempdir().unwrap();
    let store = StoreConfig {
        base: dir.path().to_str().unwrap().to_owned(),
        key: None,
    };
    let name = format!("saskia{}", common::run());
    register(&lab, &name, "saskia-secret-1").await;
    let (laptop, _laptop_sub, mut laptop_rooms) =
        syncing(&store, &lab, &name, "saskia-secret-1").await;
    let (_laptop_security_sub, mut laptop_security) = security(&laptop);
    wait_for(&mut laptop_security, "the first device verified", |s| {
        s.as_ref()
            .filter(|s| s.device == DeviceTrust::Verified && s.recovery == RecoveryStatus::Disabled)
            .map(|_| ())
    })
    .await;
    let key = laptop.new_recovery_key().await.unwrap();
    wait_for(
        &mut laptop_security,
        "recovery on and keys being backed up",
        |s| {
            s.as_ref()
                .filter(|s| s.recovery == RecoveryStatus::Enabled && s.backing_up)
                .map(|_| ())
        },
    )
    .await;
    // Something said on it, and then the device is gone: signing out waits for the backup,
    // which is from then on the only place the message's key is kept.
    let room = laptop
        .create_room(Some("Notes"), &[], true, None)
        .await
        .unwrap();
    wait_for(&mut laptop_rooms, "the notes room", |rooms| {
        find(rooms, &room).map(|_| ())
    })
    .await;
    let (on_items, mut laptop_items) = channel::<Vec<TimelineItem>>();
    let laptop_timeline = laptop.open_timeline(&room, on_items).await.unwrap();
    laptop_timeline
        .send_text("written before the reset")
        .await
        .unwrap();
    wait_for(&mut laptop_items, "the note sent", |i| {
        is_sent(i, "written before the reset")
    })
    .await;
    drop(laptop_timeline);
    laptop.logout().await.unwrap();

    // A new device, the key not at hand: the user begins starting over, and gives up where
    // the server asks for the password.
    let (phone, _phone_sub, mut phone_rooms) =
        syncing(&store, &lab, &name, "saskia-secret-1").await;
    let (_phone_security_sub, mut phone_security) = security(&phone);
    wait_for(
        &mut phone_security,
        "the new device unverified, recovery incomplete",
        |s| {
            s.as_ref()
                .filter(|s| {
                    s.device == DeviceTrust::Unverified && s.recovery == RecoveryStatus::Incomplete
                })
                .map(|_| ())
        },
    )
    .await;
    match phone.reset_identity().await.unwrap() {
        IdentityReset::Password => {}
        other => panic!("the lab's servers ask for the password before a reset, not {other:?}"),
    }
    phone.cancel_identity_reset().await;
    let after = phone
        .confirm_identity_reset(Some("saskia-secret-1".to_owned()))
        .await;
    assert!(
        matches!(after, Err(smaltino_core::Error::NoIdentityReset)),
        "{after:?}"
    );
    tokio::time::sleep(Duration::from_secs(1)).await;
    assert_eq!(
        phone_security
            .borrow()
            .as_ref()
            .map(|s| (s.device, s.recovery)),
        Some((DeviceTrust::Unverified, RecoveryStatus::Incomplete)),
        "a reset given up changed what the account has"
    );

    // The key, found after all, opens what it opened before.
    phone.recover(&key).await.unwrap();
    wait_for(
        &mut phone_security,
        "the new device verified and backing up",
        |s| {
            s.as_ref()
                .filter(|s| {
                    s.device == DeviceTrust::Verified
                        && s.recovery == RecoveryStatus::Enabled
                        && s.backing_up
                })
                .map(|_| ())
        },
    )
    .await;
    wait_for(
        &mut phone_rooms,
        "the notes room on the new device",
        |rooms| find(rooms, &room).map(|_| ()),
    )
    .await;
    let (on_items, mut phone_items) = channel::<Vec<TimelineItem>>();
    let _phone_timeline = phone.open_timeline(&room, on_items).await.unwrap();
    wait_for(
        &mut phone_items,
        "the note, readable from the backup",
        |i| has_text(i, "written before the reset"),
    )
    .await;
}

/// A new sign-in asks to be verified, the user compares emoji with a device that is already
/// trusted, and the new device is handed the account's secrets: no recovery key involved.
#[tokio::test(flavor = "multi_thread")]
#[allow(clippy::too_many_lines)] // one story, told in order
async fn emoji_verification_between_devices() {
    let Some(lab) = lab_url() else { return };
    let dir = tempfile::tempdir().unwrap();
    let store = StoreConfig {
        base: dir.path().to_str().unwrap().to_owned(),
        key: None,
    };
    let name = format!("nora{}", common::run());
    register(&lab, &name, "nora-secret-1").await;

    let (laptop, _laptop_sub, mut laptop_rooms) =
        syncing(&store, &lab, &name, "nora-secret-1").await;
    let (_laptop_security_sub, mut laptop_security) = security(&laptop);
    wait_for(&mut laptop_security, "the first device trusted", is_trusted).await;
    let (_laptop_stage_sub, mut laptop_stage) = verification(&laptop);

    // Something written before the other devices existed, to be read on them later.
    let room = laptop
        .create_room(Some("Notes"), &[], true, None)
        .await
        .unwrap();
    wait_for(&mut laptop_rooms, "the notes room", |rooms| {
        find(rooms, &room).map(|_| ())
    })
    .await;
    let (on_items, mut laptop_items) = channel::<Vec<TimelineItem>>();
    let laptop_timeline = laptop.open_timeline(&room, on_items).await.unwrap();
    laptop_timeline.send_text("note to self").await.unwrap();
    wait_for(&mut laptop_items, "the note sent", |i| {
        is_sent(i, "note to self")
    })
    .await;

    // The phone signs in and asks to be verified; the laptop accepts.
    let (phone, _phone_sub, mut phone_rooms) = syncing(&store, &lab, &name, "nora-secret-1").await;
    let (_phone_security_sub, mut phone_security) = security(&phone);
    wait_for(&mut phone_security, "the phone unverified", |s| {
        s.as_ref()
            .filter(|s| s.device == DeviceTrust::Unverified)
            .map(|_| ())
    })
    .await;
    let (_phone_stage_sub, mut phone_stage) = verification(&phone);
    ask_until_seen(&phone, &mut laptop_stage).await;
    wait_for(
        &mut phone_stage,
        "the phone waiting for an answer",
        |stage| matches!(stage, Verification::Waiting { is_self: true, .. }).then_some(()),
    )
    .await;
    let (on_phone, on_laptop) =
        accept_until_comparing(&laptop, &mut laptop_stage, &mut phone_stage).await;
    assert_eq!(on_phone.len(), 7);
    assert_eq!(on_phone, on_laptop);
    phone.confirm_verification().await.unwrap();
    wait_for(
        &mut phone_stage,
        "the phone waiting for the laptop",
        |stage| (*stage == Verification::Confirmed).then_some(()),
    )
    .await;
    laptop.confirm_verification().await.unwrap();
    for (stage, what) in [
        (&mut phone_stage, "done on the phone"),
        (&mut laptop_stage, "done on the laptop"),
    ] {
        wait_for(stage, what, |stage| {
            (*stage == Verification::Done).then_some(())
        })
        .await;
    }
    laptop.end_verification().await;
    phone.end_verification().await;

    // The phone is trusted now, holds the key to the backup, and reads the old note.
    wait_for(&mut phone_security, "the phone trusted", is_trusted).await;
    wait_for(&mut phone_rooms, "the notes room on the phone", |rooms| {
        find(rooms, &room).map(|_| ())
    })
    .await;
    let (on_items, mut phone_items) = channel::<Vec<TimelineItem>>();
    let _phone_timeline = phone.open_timeline(&room, on_items).await.unwrap();
    wait_for(&mut phone_items, "the old note on the phone", |i| {
        has_text(i, "note to self")
    })
    .await;

    // Saying that the pictures differ ends it on both sides.
    phone.request_verification().await.unwrap();
    wait_for(
        &mut laptop_stage,
        "a second request on the laptop",
        |stage| matches!(stage, Verification::Requested { .. }).then_some(()),
    )
    .await;
    laptop.accept_verification().await.unwrap();
    wait_for(
        &mut laptop_stage,
        "emoji on the laptop once more",
        emoji_shown,
    )
    .await;
    laptop.reject_verification().await.unwrap();
    wait_for(&mut phone_stage, "the mismatch on the phone", |stage| {
        matches!(stage, Verification::Cancelled { by_us: false, .. }).then_some(())
    })
    .await;
    wait_for(&mut laptop_stage, "the mismatch on the laptop", |stage| {
        matches!(stage, Verification::Cancelled { by_us: true, .. }).then_some(())
    })
    .await;
}

/// Another client replaces the account's message backup with a new one and puts its key under
/// the recovery key, as a client does that finds fault with a backup or is told to start it
/// anew. A device that held the old backup's key then has a key the server no longer takes
/// message keys for: it stays verified, and its recovery turns incomplete. Comparing emoji
/// with a device that holds the new key completes it again: the SDK as released does not
/// ask for a key in place of one it holds, and the copy of its crypto crate in `vendor/`
/// does (matrix-org/matrix-rust-sdk#7493).
#[tokio::test(flavor = "multi_thread")]
#[allow(clippy::too_many_lines)] // one story, told in order
async fn a_backup_replaced_by_another_client() {
    let Some(lab) = lab_url() else { return };
    let dir = tempfile::tempdir().unwrap();
    let store = StoreConfig {
        base: dir.path().to_str().unwrap().to_owned(),
        key: None,
    };
    let name = format!("odile{}", common::run());
    register(&lab, &name, "odile-secret-1").await;

    // The phone: the account's first device, with a recovery key and a backup.
    let (phone, _phone_sub, mut phone_rooms) = syncing(&store, &lab, &name, "odile-secret-1").await;
    let (_phone_security_sub, mut phone_security) = security(&phone);
    wait_for(&mut phone_security, "the phone verified", |s| {
        s.as_ref()
            .filter(|s| s.device == DeviceTrust::Verified && s.recovery == RecoveryStatus::Disabled)
            .map(|_| ())
    })
    .await;
    let key = phone.new_recovery_key().await.unwrap();
    wait_for(&mut phone_security, "the phone backing up", |s| {
        s.as_ref()
            .filter(|s| s.recovery == RecoveryStatus::Enabled && s.backing_up)
            .map(|_| ())
    })
    .await;

    // The other client: signed in, never verified, so it hands its new key to no device.
    let other = matrix_sdk::Client::builder()
        .homeserver_url(&lab)
        .build()
        .await
        .unwrap();
    other
        .matrix_auth()
        .login_username(&name, "odile-secret-1")
        .initial_device_display_name("another client")
        .send()
        .await
        .unwrap();
    other.encryption().backups().create().await.unwrap();
    other
        .encryption()
        .secret_storage()
        .open_secret_store(&key)
        .await
        .unwrap()
        .export_secrets()
        .await
        .unwrap();

    // The browser signs in after that and is let in with the recovery key: it holds the
    // new backup's key.
    let (web, _web_sub, _web_rooms) = syncing(&store, &lab, &name, "odile-secret-1").await;
    let (_web_security_sub, mut web_security) = security(&web);
    wait_for(&mut web_security, "the browser not verified yet", |s| {
        s.as_ref()
            .filter(|s| s.device == DeviceTrust::Unverified)
            .map(|_| ())
    })
    .await;
    web.recover(&key).await.unwrap();
    wait_for(&mut web_security, "the browser complete", |s| {
        s.as_ref()
            .filter(|s| {
                s.device == DeviceTrust::Verified
                    && s.recovery == RecoveryStatus::Enabled
                    && s.backing_up
            })
            .map(|_| ())
    })
    .await;

    // The phone gets a message key to save, and the server refuses it for the old backup.
    let room = phone
        .create_room(Some("Notes"), &[], true, None)
        .await
        .unwrap();
    wait_for(&mut phone_rooms, "the notes room", |rooms| {
        find(rooms, &room).map(|_| ())
    })
    .await;
    let (on_items, mut phone_items) = channel::<Vec<TimelineItem>>();
    let phone_timeline = phone.open_timeline(&room, on_items).await.unwrap();
    phone_timeline.send_text("note to self").await.unwrap();
    wait_for(&mut phone_items, "the note sent", |i| {
        is_sent(i, "note to self")
    })
    .await;
    wait_for(
        &mut phone_security,
        "the phone verified still, its recovery incomplete",
        |s| {
            s.as_ref()
                .filter(|s| {
                    s.device == DeviceTrust::Verified && s.recovery == RecoveryStatus::Incomplete
                })
                .map(|_| ())
        },
    )
    .await;

    // Comparing emoji with the browser, which holds everything.
    let (_phone_stage_sub, mut phone_stage) = verification(&phone);
    let (_web_stage_sub, mut web_stage) = verification(&web);
    ask_until_seen(&phone, &mut web_stage).await;
    let (on_phone, on_web) = accept_until_comparing(&web, &mut web_stage, &mut phone_stage).await;
    assert_eq!(on_phone, on_web);
    phone.confirm_verification().await.unwrap();
    wait_for(
        &mut phone_stage,
        "the phone waiting for the browser",
        |stage| (*stage == Verification::Confirmed).then_some(()),
    )
    .await;
    web.confirm_verification().await.unwrap();
    for (stage, what) in [
        (&mut phone_stage, "done on the phone"),
        (&mut web_stage, "done in the browser"),
    ] {
        wait_for(stage, what, |stage| {
            (*stage == Verification::Done).then_some(())
        })
        .await;
    }
    web.end_verification().await;
    phone.end_verification().await;
    let complete = |s: &Option<smaltino_core::Security>| {
        s.as_ref()
            .filter(|s| {
                s.device == DeviceTrust::Verified
                    && s.recovery == RecoveryStatus::Enabled
                    && s.backing_up
            })
            .map(|_| ())
    };
    // The browser hands the phone the new backup's key, which it asked for.
    wait_for(
        &mut phone_security,
        "the phone complete again, by comparing emoji",
        complete,
    )
    .await;
}

/// A new device asks to be verified, and the device that accepts begins the comparison
/// itself, as some apps do. This device answers that beginning, in a verification it
/// asked for, and does not make one of its own in the other's way: a beginning made in
/// the instant the other device's comes in has the SDK end both, and then the other
/// device waits for good (matrix-org/matrix-rust-sdk#7494).
/// So it goes with the other app's device first and last in the order that decides
/// between two beginnings, and with an app that begins at once and one that takes a
/// moment. (Twelve of these at a time is what brings the instant about: before the core
/// waited for the other device's beginning, about half of such runs stopped at
/// "Getting ready to compare".)
#[tokio::test(flavor = "multi_thread")]
async fn verifying_with_an_app_that_begins_the_comparison_itself() {
    let Some(lab) = lab_url() else { return };
    let dir = tempfile::tempdir().unwrap();
    let store = StoreConfig {
        base: dir.path().to_str().unwrap().to_owned(),
        key: None,
    };
    let kinds = [
        ("0000000000", Duration::ZERO),
        ("ZZZZZZZZZZZZ", Duration::ZERO),
        ("0000000000", Duration::from_millis(150)),
        ("ZZZZZZZZZZZZ", Duration::from_millis(150)),
    ];
    for (n, (other_device, pause)) in kinds.into_iter().enumerate() {
        let name = format!("pia{}{n}", common::run());
        register(&lab, &name, "pia-secret-1").await;
        let (other, mut compared) =
            another_app(&lab, &name, "pia-secret-1", other_device, pause).await;
        let (new, _new_sub, _new_rooms) = syncing(&store, &lab, &name, "pia-secret-1").await;
        let (_security_sub, mut new_security) = security(&new);
        wait_for(&mut new_security, "the new device not verified yet", |s| {
            s.as_ref()
                .filter(|s| s.device == DeviceTrust::Unverified)
                .map(|_| ())
        })
        .await;
        let (_stage_sub, mut stage) = verification(&new);

        // Asked once the other app has heard of the new device: it drops a request from a
        // device it has not heard of, and hears of a new sign-in only a moment after it, on
        // a busy machine seconds after. (Asked every three seconds until taken up, as this
        // was until 2026-12-01, the other app took up two requests now and then when the
        // machine was busy, and its beginning in the one given up got in the way of the
        // next: `a_beginning_in_a_request_given_up_does_not_end_the_next` in faults.rs.)
        wait_until_client_knows(&other, &new).await;
        new.request_verification().await.unwrap();
        tokio::time::timeout(TIMEOUT, compared.changed())
            .await
            .expect("the other app taking up the request")
            .expect("the other app still there");

        let here = wait_for(
            &mut stage,
            &format!(
                "emoji on the device that asked, the other being {other_device} and \
                 beginning after {pause:?}"
            ),
            emoji_shown,
        )
        .await;
        let there = tokio::time::timeout(TIMEOUT, async {
            loop {
                let comparison = compared.borrow_and_update().clone();
                if let Some(emoji) = comparison.as_ref().and_then(SasVerification::emoji) {
                    return (comparison.expect("a comparison"), emoji);
                }
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
        })
        .await
        .expect("emoji on the other app's device");
        let (comparison, emoji) = there;
        assert_eq!(
            here.iter().map(|e| e.symbol.as_str()).collect::<Vec<_>>(),
            emoji.iter().map(|e| e.symbol).collect::<Vec<_>>(),
        );
        new.confirm_verification().await.unwrap();
        comparison.confirm().await.unwrap();
        wait_for(&mut stage, "done on the device that asked", |stage| {
            (*stage == Verification::Done).then_some(())
        })
        .await;
        wait_for(&mut new_security, "the new device verified", |s| {
            s.as_ref()
                .filter(|s| s.device == DeviceTrust::Verified)
                .map(|_| ())
        })
        .await;
        new.end_verification().await;
    }
}

/// Two people verify each other by comparing emoji. The request starts the direct chat
/// between them; afterwards each is a verified member in the other's view of it.
#[tokio::test(flavor = "multi_thread")]
#[allow(clippy::too_many_lines)] // one story, told in order
async fn verifying_another_person() {
    let Some(lab) = lab_url() else { return };
    let dir = tempfile::tempdir().unwrap();
    let store = StoreConfig {
        base: dir.path().to_str().unwrap().to_owned(),
        key: None,
    };
    let run = common::run();
    let (wanda_name, yusuf_name) = (format!("wanda{run}"), format!("yusuf{run}"));
    let wanda_id = register(&lab, &wanda_name, "wanda-secret-1").await;
    let yusuf_id = register(&lab, &yusuf_name, "yusuf-secret-1").await;
    let (wanda, _wanda_sub, _wanda_rooms) =
        syncing(&store, &lab, &wanda_name, "wanda-secret-1").await;
    let (yusuf, _yusuf_sub, mut yusuf_rooms) =
        syncing(&store, &lab, &yusuf_name, "yusuf-secret-1").await;
    wanda.set_display_name("Wanda Grout").await.unwrap();
    let (_wanda_security_sub, mut wanda_security) = security(&wanda);
    let (_yusuf_security_sub, mut yusuf_security) = security(&yusuf);
    wait_for(&mut wanda_security, "wanda's device trusted", is_trusted).await;
    wait_for(&mut yusuf_security, "yusuf's device trusted", is_trusted).await;
    let (_wanda_stage_sub, mut wanda_stage) = verification(&wanda);
    let (_yusuf_stage_sub, mut yusuf_stage) = verification(&yusuf);

    // Wanda asks before any conversation exists: the request starts one, and Yusuf finds
    // it there once he has joined and looks at the room.
    wanda
        .request_verification_of_person(yusuf_id.as_str())
        .await
        .unwrap();
    wait_for(&mut wanda_stage, "wanda waiting for yusuf", |stage| {
        matches!(stage, Verification::Waiting { is_self: false, user_id, .. } if user_id == yusuf_id.as_str())
            .then_some(())
    })
    .await;
    let dm = wait_for(
        &mut yusuf_rooms,
        "the invitation on yusuf's side",
        |rooms| {
            rooms
                .iter()
                .find(|r| r.membership == Membership::Invited)
                .map(|r| r.id.clone())
        },
    )
    .await;
    yusuf.join_room(&dm).await.unwrap();
    let (on_items, _yusuf_items) = channel::<Vec<TimelineItem>>();
    let _yusuf_timeline = yusuf.open_timeline(&dm, on_items).await.unwrap();
    let asked_by = wait_for(
        &mut yusuf_stage,
        "wanda's request on yusuf's side",
        |stage| match stage {
            Verification::Requested {
                user_id,
                user_name,
                is_self: false,
                ..
            } if user_id == wanda_id.as_str() => Some(user_name.clone()),
            _ => None,
        },
    )
    .await;
    assert_eq!(asked_by.as_deref(), Some("Wanda Grout"));

    // Until they compare, Wanda sees Yusuf as someone she has not verified.
    let (on_details, mut wanda_details) = channel::<Option<RoomDetails>>();
    let _wanda_details_sub = wanda
        .subscribe_room_details(&dm, Box::new(move |d| on_details(Some(d))))
        .unwrap();
    wait_for(&mut wanda_details, "yusuf unverified for wanda", |d| {
        member(d.as_ref(), &yusuf_id)
            .filter(|m| m.verified == Some(false))
            .map(|_| ())
    })
    .await;

    yusuf.accept_verification().await.unwrap();
    let on_yusuf = wait_for(&mut yusuf_stage, "emoji on yusuf's side", emoji_shown).await;
    let on_wanda = wait_for(&mut wanda_stage, "emoji on wanda's side", emoji_shown).await;
    assert_eq!(on_yusuf.len(), 7);
    assert_eq!(on_yusuf, on_wanda);
    wanda.confirm_verification().await.unwrap();
    wait_for(
        &mut wanda_stage,
        "wanda waiting for yusuf to confirm",
        |stage| (*stage == Verification::Confirmed).then_some(()),
    )
    .await;
    yusuf.confirm_verification().await.unwrap();
    for (stage, what) in [
        (&mut wanda_stage, "done on wanda's side"),
        (&mut yusuf_stage, "done on yusuf's side"),
    ] {
        wait_for(stage, what, |stage| {
            (*stage == Verification::Done).then_some(())
        })
        .await;
    }
    wanda.end_verification().await;
    yusuf.end_verification().await;

    // Each is now a verified member in the other's view of the conversation.
    wait_for(&mut wanda_details, "yusuf verified for wanda", |d| {
        member(d.as_ref(), &yusuf_id)
            .filter(|m| m.verified == Some(true))
            .map(|_| ())
    })
    .await;
    let (on_details, mut yusuf_details) = channel::<Option<RoomDetails>>();
    let _yusuf_details_sub = yusuf
        .subscribe_room_details(&dm, Box::new(move |d| on_details(Some(d))))
        .unwrap();
    wait_for(&mut yusuf_details, "wanda verified for yusuf", |d| {
        member(d.as_ref(), &wanda_id)
            .filter(|m| m.verified == Some(true))
            .map(|_| ())
    })
    .await;
}

/// Asked to verify, someone gets the request in the direct chat with them, and the SDK asks
/// them back into it first if they had left. That is the SDK's own doing, not the user's,
/// and it hands over none of the conversation's history: before matrix-sdk 0.20.1 it did,
/// as an invitation the user sends does (MSC4268), and a server that passed another room
/// off as the direct chat could so have the history of any encrypted room handed to whom it
/// chose (GHSA-5wm5-prvm-whmh). What was said while they were away stays closed to them; an
/// invitation the user sends still hands it over
/// (`the_history_of_an_encrypted_room_is_shared_with_whoever_is_invited`).
#[tokio::test(flavor = "multi_thread")]
#[allow(clippy::too_many_lines)] // one story, told in order
async fn asked_back_to_verify_without_the_history() {
    let Some(lab) = lab_url() else { return };
    let dir = tempfile::tempdir().unwrap();
    let store = StoreConfig {
        base: dir.path().to_str().unwrap().to_owned(),
        key: None,
    };
    let run = common::run();
    let (vera_name, wout_name) = (format!("veraback{run}"), format!("woutback{run}"));
    register(&lab, &vera_name, "vera-secret-1").await;
    let wout_id = register(&lab, &wout_name, "wout-secret-1").await;
    // Vera through a proxy, which sees whether she hands anything over.
    let proxy = Proxy::start(&lab);
    let (vera, _vera_sub, _vera_rooms) =
        syncing(&store, proxy.url(), &vera_name, "vera-secret-1").await;
    let (wout, _wout_sub, mut wout_rooms) =
        syncing(&store, &lab, &wout_name, "wout-secret-1").await;
    let (_vera_security_sub, mut vera_security) = security(&vera);
    let (_wout_security_sub, mut wout_security) = security(&wout);
    wait_for(&mut vera_security, "vera's device trusted", is_trusted).await;
    wait_for(&mut wout_security, "wout's device trusted", is_trusted).await;

    // A direct chat they were both in, which Wout left.
    let dm = vera.start_direct_chat(wout_id.as_str()).await.unwrap();
    wait_for(&mut wout_rooms, "wout's invitation", |rooms| {
        find(rooms, &dm)
            .filter(|r| r.membership == Membership::Invited)
            .map(|_| ())
    })
    .await;
    wout.join_room(&dm).await.unwrap();
    wait_for(&mut wout_rooms, "the chat joined in wout's list", |rooms| {
        find(rooms, &dm)
            .filter(|r| r.membership == Membership::Joined)
            .map(|_| ())
    })
    .await;
    let (on_details, mut vera_details) = channel::<Option<RoomDetails>>();
    let _vera_details_sub = vera
        .subscribe_room_details(&dm, Box::new(move |d| on_details(Some(d))))
        .unwrap();
    wait_for(&mut vera_details, "wout in the chat for vera", |d| {
        member(d.as_ref(), &wout_id)
            .filter(|m| m.membership == Membership::Joined)
            .map(|_| ())
    })
    .await;
    // He reads what she says before he goes, so that his device has caught up with his
    // joining.
    let (on_items, mut vera_items) = channel::<Vec<TimelineItem>>();
    let vera_timeline = vera.open_timeline(&dm, on_items).await.unwrap();
    vera_timeline.send_text("before you go").await.unwrap();
    {
        let (on_items, mut wout_items) = channel::<Vec<TimelineItem>>();
        let _wout_timeline = wout.open_timeline(&dm, on_items).await.unwrap();
        wait_for(&mut wout_items, "wout reads vera before he goes", |items| {
            has_text(items, "before you go")
        })
        .await;
    }
    wout.leave_room(&dm).await.unwrap();
    wait_for(&mut wout_rooms, "the chat gone from wout's list", |rooms| {
        find(rooms, &dm).is_none().then_some(())
    })
    .await;
    let started = tokio::time::Instant::now();
    while !wout
        .left_rooms()
        .await
        .unwrap()
        .iter()
        .any(|r| r.room_id == dm)
    {
        assert!(
            started.elapsed() < TIMEOUT,
            "the chat never among wout's rooms left"
        );
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    wait_for(&mut vera_details, "wout gone from the chat for vera", |d| {
        (d.is_some() && member(d.as_ref(), &wout_id).is_none()).then_some(())
    })
    .await;
    // What Vera says while he is away is encrypted for her devices alone.
    vera_timeline
        .send_text("said while wout was away")
        .await
        .unwrap();
    wait_while_sending(
        &mut vera_items,
        "the message to reach the server",
        |items| is_sent(items, "said while wout was away"),
    )
    .await;

    // Vera asks him to verify: the SDK asks him back into the chat, and he comes.
    let (_vera_stage_sub, mut vera_stage) = verification(&vera);
    let (_wout_stage_sub, mut wout_stage) = verification(&wout);
    let uploads = serde_json::json!({ "method": "POST", "path": r"/media/(v3/)?upload", "token": token(&vera) });
    vera.request_verification_of_person(wout_id.as_str())
        .await
        .unwrap();
    let invited =
        serde_json::json!({ "method": "POST", "path": "/invite$", "token": token(&vera) });
    proxy
        .wait_for("vera's client asking wout back", &invited, |sent| {
            sent.iter()
                .any(|s| s.state == "done" && s.status == Some(200))
                .then_some(())
        })
        .await;
    // His list has the invitation, though he joined through this device less than two
    // minutes before (`invited_back_moments_after_leaving_is_an_invitation`).
    wait_for(&mut wout_rooms, "wout asked back in", |rooms| {
        find(rooms, &dm)
            .filter(|r| r.membership == Membership::Invited)
            .map(|_| ())
    })
    .await;
    // The history goes as a file of keys, uploaded before the invitation: there is none.
    let handed = proxy.log(&uploads).await;
    assert!(
        handed.is_empty(),
        "vera handed the chat's history over: {handed:#?}"
    );
    wout.join_room(&dm).await.unwrap();
    let (on_items, mut wout_items) = channel::<Vec<TimelineItem>>();
    let _wout_timeline = wout.open_timeline(&dm, on_items).await.unwrap();
    wait_for(&mut wout_stage, "vera's request on wout's side", |stage| {
        matches!(stage, Verification::Requested { is_self: false, .. }).then_some(())
    })
    .await;

    // They verify each other all the same.
    wout.accept_verification().await.unwrap();
    let on_wout = wait_for(&mut wout_stage, "emoji on wout's side", emoji_shown).await;
    let on_vera = wait_for(&mut vera_stage, "emoji on vera's side", emoji_shown).await;
    assert_eq!(on_wout, on_vera);
    vera.confirm_verification().await.unwrap();
    wout.confirm_verification().await.unwrap();
    for (stage, what) in [
        (&mut vera_stage, "done on vera's side"),
        (&mut wout_stage, "done on wout's side"),
    ] {
        wait_for(stage, what, |stage| {
            (*stage == Verification::Done).then_some(())
        })
        .await;
    }

    // And what was said while he was away is still closed to him.
    let closed = wait_for(
        &mut wout_items,
        "the message from while away, unreadable",
        |items| {
            items
                .iter()
                .any(|i| {
                    matches!(
                        i,
                        TimelineItem::Event {
                            body: EventBody::UnableToDecrypt,
                            ..
                        }
                    )
                })
                .then(|| items.clone())
        },
    )
    .await;
    assert!(
        has_text(&closed, "said while wout was away").is_none(),
        "wout read what was said while he was away"
    );
    let still = wout_items.borrow().clone();
    assert!(
        has_text(&still, "said while wout was away").is_none(),
        "wout read what was said while he was away"
    );
    assert!(
        proxy.log(&uploads).await.is_empty(),
        "vera handed the chat's history over"
    );
}

/// A small picture: 64 by 48 pixels.
const PICTURE: &[u8] = include_bytes!("../../../tests/fixtures/picture.png");
/// One second of a tone.
const TONE: &[u8] = include_bytes!("../../../tests/fixtures/tone.ogg");

/// A name and a picture for oneself, seen by someone else; and a picture sent in an
/// encrypted conversation, which arrives as the same bytes.
#[tokio::test(flavor = "multi_thread")]
#[allow(clippy::too_many_lines)] // one story, told in order
async fn pictures_and_profile() {
    let Some(lab) = lab_url() else { return };
    let dir = tempfile::tempdir().unwrap();
    let store = StoreConfig {
        base: dir.path().to_str().unwrap().to_owned(),
        key: None,
    };
    let run = common::run();
    let (olga_name, pete_name) = (format!("olga{run}"), format!("pete{run}"));
    let olga_id = register(&lab, &olga_name, "olga-secret-1").await;
    let pete_id = register(&lab, &pete_name, "pete-secret-1").await;
    let (olga, _olga_sub, mut olga_rooms) =
        syncing(&store, &lab, &olga_name, "olga-secret-1").await;
    let (pete, _pete_sub, mut pete_rooms) =
        syncing(&store, &lab, &pete_name, "pete-secret-1").await;

    // A new account has a profile to read, without a picture.
    let fresh = olga.profile().await.unwrap();
    assert_eq!(
        (fresh.user_id.as_str(), fresh.avatar_url),
        (olga_id.as_str(), None)
    );

    olga.set_display_name("  Olga O.  ").await.unwrap();
    let avatar = olga
        .set_avatar("image/png", PICTURE.to_vec())
        .await
        .unwrap();
    let own = olga.profile().await.unwrap();
    assert_eq!(own.display_name.as_deref(), Some("Olga O."));
    assert_eq!(own.avatar_url.as_deref(), Some(avatar.as_str()));
    assert!(matches!(
        olga.set_avatar("not a type", Vec::new()).await,
        Err(smaltino_core::Error::BadMime(_))
    ));

    // Pete finds her with her name and picture, and can load the picture, scaled down.
    let found = pete
        .find_person(olga_id.as_str())
        .await
        .unwrap()
        .expect("olga exists");
    assert_eq!(found.display_name.as_deref(), Some("Olga O."));
    assert_eq!(found.avatar_url.as_deref(), Some(avatar.as_str()));
    let small = pete.avatar(&avatar, 32).await.unwrap();
    assert!(
        small.starts_with(b"\x89PNG") || small.starts_with(b"\xff\xd8"),
        "not a picture: {:?}",
        &small[..small.len().min(16)]
    );

    // Their conversation is named after her and wears her picture on Pete's side.
    let dm = olga.start_direct_chat(pete_id.as_str()).await.unwrap();
    wait_for(&mut pete_rooms, "pete's invitation", |rooms| {
        find(rooms, &dm)
            .filter(|r| r.membership == Membership::Invited)
            .map(|_| ())
    })
    .await;
    pete.join_room(&dm).await.unwrap();
    // Her name and picture on it come from what the server says about the room's members.
    wait_for(
        &mut pete_rooms,
        "the conversation with olga's name and picture",
        |rooms| {
            find(rooms, &dm)
                .filter(|r| {
                    r.membership == Membership::Joined
                        && r.name == "Olga O."
                        && r.avatar_url.as_deref() == Some(avatar.as_str())
                })
                .map(|_| ())
        },
    )
    .await;
    wait_for(&mut olga_rooms, "pete in the conversation", |rooms| {
        find(rooms, &dm).filter(|r| r.member_count == 2).map(|_| ())
    })
    .await;
    wait_until_reachable(&lab, &pete).await;

    // A picture with a caption. The room is encrypted, so the file is too.
    let (on_items, _olga_items) = channel::<Vec<TimelineItem>>();
    let olga_timeline = olga.open_timeline(&dm, on_items).await.unwrap();
    olga_timeline
        .send_file(Attachment {
            filename: "glass.png".to_owned(),
            mime: "image/png".to_owned(),
            bytes: PICTURE.to_vec(),
            width: Some(64),
            height: Some(48),
            duration: None,
            caption: Some("the new glass".to_owned()),
            // The picture is small; it stands in for its own thumbnail here.
            thumbnail: Some(Thumbnail {
                mime: "image/png".to_owned(),
                bytes: PICTURE.to_vec(),
                width: 64,
                height: 48,
            }),
            voice: None,
        })
        .await
        .unwrap();
    let (on_items, mut pete_items) = channel::<Vec<TimelineItem>>();
    let _pete_timeline = pete.open_timeline(&dm, on_items).await.unwrap();
    let source = wait_for(&mut pete_items, "the picture at pete", |items| {
        items.iter().find_map(|item| match item {
            TimelineItem::Event {
                body:
                    EventBody::Media {
                        media: MediaKind::Image,
                        text,
                        filename,
                        source,
                        mime,
                        size,
                        width,
                        height,
                        thumbnail,
                        ..
                    },
                ..
            } if text == "the new glass" => {
                assert_eq!(filename, "glass.png");
                assert_eq!(mime.as_deref(), Some("image/png"));
                assert_eq!(*size, Some(PICTURE.len() as u64));
                assert_eq!((*width, *height), (Some(64), Some(48)));
                Some((source.clone(), thumbnail.clone()))
            }
            _ => None,
        })
    })
    .await;
    let (source, thumbnail) = source;
    assert!(
        source.contains("\"file\"") || source.contains("\"key\""),
        "the picture was sent unencrypted"
    );
    assert_eq!(pete.media(&source).await.unwrap(), PICTURE);
    // The thumbnail travels with it, encrypted the same way.
    let thumbnail = thumbnail.expect("a thumbnail");
    assert!(
        thumbnail.contains("\"key\""),
        "the thumbnail was sent unencrypted"
    );
    assert_eq!(pete.media(&thumbnail).await.unwrap(), PICTURE);
    assert!(matches!(
        pete.media("nonsense").await,
        Err(smaltino_core::Error::BadMediaSource)
    ));

    // Sound travels the same way, with how long it plays.
    olga_timeline
        .send_file(Attachment {
            filename: "tone.ogg".to_owned(),
            mime: "audio/ogg".to_owned(),
            bytes: TONE.to_vec(),
            width: None,
            height: None,
            duration: Some(1000),
            thumbnail: None,
            voice: None,
            caption: None,
        })
        .await
        .unwrap();
    let source = wait_for(&mut pete_items, "the sound at pete", |items| {
        items.iter().find_map(|item| match item {
            TimelineItem::Event {
                body:
                    EventBody::Media {
                        media: MediaKind::Audio,
                        filename,
                        source,
                        mime,
                        duration,
                        ..
                    },
                ..
            } => {
                assert_eq!(filename, "tone.ogg");
                assert_eq!(mime.as_deref(), Some("audio/ogg"));
                assert_eq!(*duration, Some(1000));
                Some(source.clone())
            }
            _ => None,
        })
    })
    .await;
    assert_eq!(pete.media(&source).await.unwrap(), TONE);

    // A voice message is sound marked as such, with its loudness over time.
    olga_timeline
        .send_file(Attachment {
            filename: "voice.ogg".to_owned(),
            mime: "audio/ogg".to_owned(),
            bytes: TONE.to_vec(),
            width: None,
            height: None,
            duration: Some(1000),
            thumbnail: None,
            caption: None,
            voice: Some(vec![0.1, 0.5, 1.0]),
        })
        .await
        .unwrap();
    wait_for(&mut pete_items, "the voice message at pete", |items| {
        items.iter().find_map(|item| match item {
            TimelineItem::Event {
                body:
                    EventBody::Media {
                        media: MediaKind::Audio,
                        filename,
                        voice: true,
                        waveform,
                        duration,
                        ..
                    },
                ..
            } if filename == "voice.ogg" => {
                assert_eq!(*duration, Some(1000));
                assert_eq!(waveform, &[102, 512, 1024]);
                Some(())
            }
            _ => None,
        })
    })
    .await;
}

/// The item `id` of the message with this text, once it has reached the server.
fn sent_message(items: &[TimelineItem], wanted: &str) -> Option<String> {
    sent_ids(items, wanted).map(|(id, _)| id)
}

/// The timeline item and its server event. A redaction names the latter.
fn sent_ids(items: &[TimelineItem], wanted: &str) -> Option<(String, String)> {
    items.iter().find_map(|item| match item {
        TimelineItem::Event {
            id,
            event_id: Some(event_id),
            actionable: true,
            ..
        } if text_of(item) == Some(wanted) => Some((id.clone(), event_id.clone())),
        _ => None,
    })
}

/// How many reacted with `key` to the message with this text, and whether the user did.
fn reaction(items: &[TimelineItem], message: &str, key: &str) -> Option<(u32, bool)> {
    items.iter().find_map(|item| match item {
        TimelineItem::Event { reactions, .. } if text_of(item) == Some(message) => reactions
            .iter()
            .find(|r| r.key == key)
            .map(|r| (r.count, r.own)),
        _ => None,
    })
}

/// Check the actual redaction from another account. The target moved into
/// the event content in room version 11.
async fn check_redaction(lab: &str, token: &str, room: &str, target: &str, reason: Option<&str>) {
    let client = reqwest::Client::new();
    for _ in 0..100 {
        let history: serde_json::Value = client
            .get(format!(
                "{lab}/_matrix/client/v3/rooms/{room}/messages?dir=b&limit=50"
            ))
            .bearer_auth(token)
            .send()
            .await
            .unwrap()
            .error_for_status()
            .unwrap()
            .json()
            .await
            .unwrap();
        if let Some(event) = history["chunk"].as_array().unwrap().iter().find(|e| {
            e["type"] == "m.room.redaction"
                && (e["content"]["redacts"] == target || e["redacts"] == target)
        }) {
            assert_eq!(
                event["content"].get("reason"),
                reason.map(serde_json::Value::from).as_ref()
            );
            return;
        }
        tokio::time::sleep(Duration::from_millis(300)).await;
    }
    panic!("No redaction for {target}");
}

/// Answering, correcting, reacting to and deleting messages, as both people see it.
#[tokio::test(flavor = "multi_thread")]
#[allow(clippy::too_many_lines)] // one story, told in order
async fn replies_edits_reactions_and_deletion() {
    let Some(lab) = lab_url() else { return };
    let dir = tempfile::tempdir().unwrap();
    let store = StoreConfig {
        base: dir.path().to_str().unwrap().to_owned(),
        key: None,
    };
    let run = common::run();
    let (quinn_name, rosa_name) = (format!("quinn{run}"), format!("rosa{run}"));
    register(&lab, &quinn_name, "quinn-secret-1").await;
    let rosa_id = register(&lab, &rosa_name, "rosa-secret-1").await;
    let (quinn, _quinn_sub, mut quinn_rooms) =
        syncing(&store, &lab, &quinn_name, "quinn-secret-1").await;
    let (rosa, _rosa_sub, mut rosa_rooms) =
        syncing(&store, &lab, &rosa_name, "rosa-secret-1").await;

    let room = quinn
        .create_room(Some("Kiln"), &[rosa_id.to_string()], true, None)
        .await
        .unwrap();
    wait_for(&mut rosa_rooms, "rosa's invitation", |rooms| {
        find(rooms, &room)
            .filter(|r| r.membership == Membership::Invited)
            .map(|_| ())
    })
    .await;
    rosa.join_room(&room).await.unwrap();
    wait_for(&mut quinn_rooms, "rosa in the room", |rooms| {
        find(rooms, &room)
            .filter(|r| r.member_count == 2)
            .map(|_| ())
    })
    .await;
    wait_until_reachable(&lab, &rosa).await;
    let (on_items, mut quinn_items) = channel::<Vec<TimelineItem>>();
    let quinn_timeline = quinn.open_timeline(&room, on_items).await.unwrap();
    let (on_items, mut rosa_items) = channel::<Vec<TimelineItem>>();
    let rosa_timeline = rosa.open_timeline(&room, on_items).await.unwrap();

    quinn_timeline
        .send_text("the kiln is at 800 degrees")
        .await
        .unwrap();
    let (at_quinn, question_id) = wait_for(&mut quinn_items, "quinn's message sent", |items| {
        sent_ids(items, "the kiln is at 800 degrees")
    })
    .await;
    let at_rosa = wait_for(&mut rosa_items, "quinn's message at rosa", |items| {
        sent_message(items, "the kiln is at 800 degrees")
    })
    .await;

    // Rosa answers it; Quinn sees the answer with what it answers.
    rosa_timeline
        .send_reply(&at_rosa, "too hot for the blue", &[])
        .await
        .unwrap();
    wait_for(
        &mut quinn_items,
        "rosa's answer at quinn, quoting his message",
        |items| {
            items.iter().find_map(|item| match item {
                TimelineItem::Event {
                    reply_to: Some(quoted),
                    ..
                } if text_of(item) == Some("too hot for the blue")
                    && quoted.text.as_deref() == Some("the kiln is at 800 degrees")
                    && quoted.sender.as_deref() == Some(quinn_name.as_str()) =>
                {
                    Some(())
                }
                _ => None,
            })
        },
    )
    .await;

    // Quinn corrects his message; Rosa sees the new words, marked as edited. She may not
    // change his message herself.
    quinn_timeline
        .edit(&at_quinn, "the kiln is at 780 degrees")
        .await
        .unwrap();
    wait_for(&mut rosa_items, "the correction at rosa", |items| {
        items
            .iter()
            .any(|item| matches!(item, TimelineItem::Event { edited: true, editable: false, .. } if text_of(item) == Some("the kiln is at 780 degrees")))
            .then_some(())
    })
    .await;
    assert!(rosa_timeline.edit(&at_rosa, "mine now").await.is_err());
    // Its versions, at the other side: as it was sent, then as it was corrected.
    let versions = rosa_timeline.edit_history(&at_rosa).await.unwrap();
    assert_eq!(
        versions.iter().map(|v| v.text.as_str()).collect::<Vec<_>>(),
        ["the kiln is at 800 degrees", "the kiln is at 780 degrees"]
    );

    // Reactions are counted, and each side knows which are its own.
    let message = "the kiln is at 780 degrees";
    rosa_timeline.toggle_reaction(&at_rosa, "👍").await.unwrap();
    wait_for(&mut quinn_items, "rosa's reaction at quinn", |items| {
        (reaction(items, message, "👍") == Some((1, false))).then_some(())
    })
    .await;
    quinn_timeline
        .toggle_reaction(&at_quinn, "👍")
        .await
        .unwrap();
    wait_for(&mut rosa_items, "both reactions at rosa", |items| {
        (reaction(items, message, "👍") == Some((2, true))).then_some(())
    })
    .await;
    quinn_timeline
        .toggle_reaction(&at_quinn, "👍")
        .await
        .unwrap();
    wait_for(&mut rosa_items, "quinn's reaction taken back", |items| {
        (reaction(items, message, "👍") == Some((1, true))).then_some(())
    })
    .await;

    // Rosa deletes her answer: both see that a message was deleted, not what it said.
    let (answer, answer_id) = wait_for(&mut rosa_items, "rosa's answer sent", |items| {
        sent_ids(items, "too hot for the blue")
    })
    .await;
    rosa_timeline
        .delete_with_reason(&answer, Some("  wrong glaze  "))
        .await
        .unwrap();
    for (items, whose) in [(&mut quinn_items, "quinn"), (&mut rosa_items, "rosa")] {
        wait_for(items, &format!("the answer deleted for {whose}"), |items| {
            let gone = has_text(items, "too hot for the blue").is_none();
            let noted = items.iter().any(|item| {
                matches!(
                    item,
                    TimelineItem::Event {
                        body: EventBody::Redacted,
                        ..
                    }
                )
            });
            (gone && noted).then_some(())
        })
        .await;
    }
    check_redaction(&lab, &token(&quinn), &room, &answer_id, Some("wrong glaze")).await;
    quinn_timeline
        .delete_with_reason(&at_quinn, Some(" \t\u{2003} "))
        .await
        .unwrap();
    check_redaction(&lab, &token(&rosa), &room, &question_id, None).await;
    let unknown = rosa_timeline.delete("no such item").await;
    assert!(
        matches!(unknown, Err(smaltino_core::Error::UnknownMessage)),
        "{unknown:?}"
    );
}

/// The formatting of the message with this text, if it has any.
fn html_of<'a>(items: &'a [TimelineItem], wanted: &str) -> Option<&'a str> {
    items.iter().find_map(|item| match item {
        TimelineItem::Event {
            body: EventBody::Text { text, html },
            ..
        } if text == wanted => html.as_deref(),
        _ => None,
    })
}

/// Markdown goes out as formatting and comes back as safe HTML; what someone else sends as
/// HTML arrives without anything that could run.
#[tokio::test(flavor = "multi_thread")]
#[allow(clippy::too_many_lines)] // one story, told in order
async fn formatted_text() {
    let Some(lab) = lab_url() else { return };
    let dir = tempfile::tempdir().unwrap();
    let store = StoreConfig {
        base: dir.path().to_str().unwrap().to_owned(),
        key: None,
    };
    let run = common::run();
    let (sam_name, tess_name) = (format!("sam{run}"), format!("tess{run}"));
    register(&lab, &sam_name, "sam-secret-1").await;
    let tess_id = register(&lab, &tess_name, "tess-secret-1").await;
    let (sam, _sam_sub, mut sam_rooms) = syncing(&store, &lab, &sam_name, "sam-secret-1").await;
    let (tess, _tess_sub, mut tess_rooms) =
        syncing(&store, &lab, &tess_name, "tess-secret-1").await;
    // Not encrypted, so that a message can also be put in over the plain API below.
    let room = sam
        .create_room(Some("Formats"), &[tess_id.to_string()], false, None)
        .await
        .unwrap();
    wait_for(&mut tess_rooms, "tess's invitation", |rooms| {
        find(rooms, &room)
            .filter(|r| r.membership == Membership::Invited)
            .map(|_| ())
    })
    .await;
    tess.join_room(&room).await.unwrap();
    wait_for(&mut sam_rooms, "tess in the room", |rooms| {
        find(rooms, &room)
            .filter(|r| r.member_count == 2)
            .map(|_| ())
    })
    .await;
    let (on_items, mut sam_items) = channel::<Vec<TimelineItem>>();
    let sam_timeline = sam.open_timeline(&room, on_items).await.unwrap();
    let (on_items, mut tess_items) = channel::<Vec<TimelineItem>>();
    let _tess_timeline = tess.open_timeline(&room, on_items).await.unwrap();

    // Markdown: the words travel as typed, the formatting beside them.
    let typed = "the **blue** sheet, `B-7`\nsecond line";
    sam_timeline.send_text(typed).await.unwrap();
    let html = wait_for(&mut tess_items, "the formatted message at tess", |items| {
        html_of(items, typed).map(str::to_owned)
    })
    .await;
    assert!(html.contains("<strong>blue</strong>"), "{html}");
    assert!(html.contains("<code>B-7</code>"), "{html}");
    assert!(html.contains("<br"), "a line break is kept: {html}");

    // Plain words stay plain.
    sam_timeline
        .send_text("nothing special here")
        .await
        .unwrap();
    wait_for(&mut tess_items, "the plain message at tess", |items| {
        has_text(items, "nothing special here")
    })
    .await;
    assert_eq!(html_of(&tess_items.borrow(), "nothing special here"), None);

    // An answer right under a quoted line is no part of the quote, though Markdown has it so;
    // nor is one that is corrected.
    let outside = |html: &str, answer: &str| {
        let (quote, after) = html.split_once("</blockquote>").expect(html);
        assert!(
            quote.contains("<blockquote>") && quote.contains("The glaze is blue."),
            "{html}"
        );
        assert!(!quote.contains(answer) && after.contains(answer), "{html}");
    };
    let quoting = "> The glaze is blue.\nit is not";
    sam_timeline.send_text(quoting).await.unwrap();
    let html = wait_for(
        &mut tess_items,
        "the quote and its answer at tess",
        |items| html_of(items, quoting).map(str::to_owned),
    )
    .await;
    outside(&html, "it is not");
    let answered = wait_for(&mut sam_items, "the answer sent", |items| {
        is_sent(items, quoting)?;
        items
            .iter()
            .find(|item| text_of(item) == Some(quoting))
            .map(|item| item.id().to_owned())
    })
    .await;
    let corrected = "> The glaze is blue.\nit is green";
    sam_timeline.edit(&answered, corrected).await.unwrap();
    let html = wait_for(&mut tess_items, "the corrected answer at tess", |items| {
        html_of(items, corrected).map(str::to_owned)
    })
    .await;
    outside(&html, "it is green");

    // HTML from another client, hostile parts included.
    let token = api_login(&lab, &sam_name, "sam-secret-1").await;
    let hostile = serde_json::json!({
        "msgtype": "m.text",
        "body": "from another client",
        "format": "org.matrix.custom.html",
        "formatted_body": "<em>from</em> another client<script>alert(1)</script><img src=\"x\" onerror=\"alert(1)\"><a href=\"javascript:alert(1)\">.</a>",
    });
    let sent = reqwest::Client::new()
        .put(format!(
            "{lab}/_matrix/client/v3/rooms/{room}/send/m.room.message/formatted-{run}"
        ))
        .bearer_auth(&token)
        .json(&hostile)
        .send()
        .await
        .expect("lab server reachable");
    assert!(sent.status().is_success(), "{}", sent.status());
    let html = wait_for(
        &mut tess_items,
        "the other client's message at tess",
        |items| html_of(items, "from another client").map(str::to_owned),
    )
    .await;
    // The SDK has already dropped the tags it does not allow and kept their text, so the
    // words of the script are still there, as words. Nothing that could run or load is.
    assert_eq!(html, "<em>from</em> another clientalert(1).");

    // Pointing at someone: the words as typed stay in the plain text, become a link to the
    // person in the formatted text, and the person's client is told that they are meant.
    sam_timeline
        .send_message(
            "a word for @Tess: the sheet is yours",
            &[Mention {
                user_id: tess_id.to_string(),
                text: "@Tess".to_owned(),
            }],
        )
        .await
        .unwrap();
    let html = wait_for(&mut tess_items, "the mention at tess", |items| {
        items.iter().find_map(|item| match item {
            TimelineItem::Event {
                body: EventBody::Text { text, html },
                highlighted,
                ..
            } if text == "a word for @Tess: the sheet is yours" => {
                assert!(*highlighted, "tess is meant, which her timeline marks");
                html.clone()
            }
            _ => None,
        })
    })
    .await;
    assert!(
        html.contains(&format!(
            "<a href=\"https://matrix.to/#/{tess_id}\">Tess</a>"
        )),
        "{html}"
    );
    assert!(
        !tess_items.borrow().iter().any(|item| matches!(item, TimelineItem::Event { highlighted: true, .. } if text_of(item) == Some(typed))),
        "a message that names nobody is not marked"
    );
}

/// A name written with an "@" that stands for exactly one other member is a mention, though
/// it was not chosen from the names offered: by the name they go by, the first part of their ID, or their
/// whole ID, the first two also in another case; in a new message, an answer, a correction
/// and the words under a file. A name that two go by, in any case, and one in code, stay
/// words. Checked in the events as the server has them: the person in `m.mentions`, a link
/// to them in the formatting. The conversation has the file's words with that formatting.
#[tokio::test(flavor = "multi_thread")]
#[allow(clippy::too_many_lines)] // one story, told in order
async fn a_name_typed_in_full_is_a_mention() {
    let Some(lab) = lab_url() else { return };
    let dir = tempfile::tempdir().unwrap();
    let store = StoreConfig {
        base: dir.path().to_str().unwrap().to_owned(),
        key: None,
    };
    let run = common::run();
    let nia_name = format!("nia{run}");
    register(&lab, &nia_name, "nia-secret-1").await;
    let (nia, _nia_sub, mut nia_rooms) = syncing(&store, &lab, &nia_name, "nia-secret-1").await;
    // Tess goes by "Tess Ray"; the other two both go by "Twin". They are in the room over
    // the plain API.
    let http = reqwest::Client::new();
    let mut others = Vec::new();
    for (who, shown) in [("ray", "Tess Ray"), ("uno", "Twin"), ("duo", "Twin")] {
        let name = format!("{who}{run}");
        let password = format!("{who}-secret-1");
        let id = register(&lab, &name, &password).await;
        let token = api_login(&lab, &name, &password).await;
        let set = http
            .put(format!("{lab}/_matrix/client/v3/profile/{id}/displayname"))
            .bearer_auth(&token)
            .json(&serde_json::json!({ "displayname": shown }))
            .send()
            .await
            .expect("lab server reachable");
        assert!(set.status().is_success(), "{}", set.status());
        others.push((id, token));
    }
    let tess_id = others[0].0.clone();
    let invited: Vec<String> = others.iter().map(|(id, _)| id.to_string()).collect();
    // Not encrypted, so that the events can be read over the plain API below.
    let room = nia
        .create_room(Some("Names"), &invited, false, None)
        .await
        .unwrap();
    for (_, token) in &others {
        let joined = http
            .post(format!("{lab}/_matrix/client/v3/rooms/{room}/join"))
            .bearer_auth(token)
            .json(&serde_json::json!({}))
            .send()
            .await
            .expect("lab server reachable");
        assert!(joined.status().is_success(), "{}", joined.status());
    }
    wait_for(&mut nia_rooms, "all four in the room", |rooms| {
        find(rooms, &room)
            .filter(|r| r.member_count == 4)
            .map(|_| ())
    })
    .await;
    let (on_items, mut items) = channel::<Vec<TimelineItem>>();
    let timeline = nia.open_timeline(&room, on_items).await.unwrap();

    // Each of these is written as plain words, no name chosen: whether it points at Tess.
    let tess_local = tess_id.localpart();
    let written = [
        ("@Tess Ray hello\nand a second line".to_owned(), true),
        (format!("thanks @{tess_local}!"), true),
        (format!("{tess_id} in full"), true),
        ("@Twin which of you?".to_owned(), false),
        ("in code: `@Tess Ray`".to_owned(), false),
        ("mail@Tess Ray is no name".to_owned(), false),
        // In letters of another case,
        // where it still says who.
        ("@tess ray in lower case".to_owned(), true),
        (format!("@{} shouting", tess_local.to_uppercase()), true),
        ("@TWIN which of you?".to_owned(), false),
    ];
    for (text, _) in &written {
        timeline.send_text(text).await.unwrap();
        wait_for(&mut items, "the message sent", |items| is_sent(items, text)).await;
    }
    let nia_id = nia.user_id().to_owned();
    let points_at_tess = |content: &serde_json::Value| {
        let meant = content["m.mentions"]["user_ids"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        let linked = content["formatted_body"]
            .as_str()
            .is_some_and(|html| html.contains(&format!("href=\"https://matrix.to/#/{tess_id}\"")));
        (meant == [serde_json::json!(tess_id.as_str())], linked)
    };
    let sent = sent_contents(&lab, &token(&nia), &room, &nia_id, written.len()).await;
    for (text, meant) in &written {
        let content = content_of(&sent, text);
        assert_eq!(
            points_at_tess(&content),
            (*meant, *meant),
            "{text:?}: {content:#}"
        );
        if !meant {
            assert!(
                content["m.mentions"]["user_ids"]
                    .as_array()
                    .is_none_or(Vec::is_empty),
                "{text:?} points at no one: {content:#}"
            );
        }
    }
    // A mention at the start keeps the line break after it.
    let html = content_of(&sent, &written[0].0)["formatted_body"]
        .as_str()
        .unwrap()
        .to_owned();
    assert!(html.contains("Tess Ray</a> hello<br"), "{html}");
    // The words of a mention in another case are as written.
    let html = content_of(&sent, &written[6].0)["formatted_body"]
        .as_str()
        .unwrap()
        .to_owned();
    assert!(html.contains(">tess ray</a> in lower case"), "{html}");

    // An answer, a correction of the message for the twins, and the words under a file.
    let id_of = |items: &[TimelineItem], wanted: &str| {
        items.iter().find_map(|item| match item {
            TimelineItem::Event { id, .. } if text_of(item) == Some(wanted) => Some(id.clone()),
            _ => None,
        })
    };
    let first = id_of(&items.borrow(), &written[0].0).expect("the first message");
    timeline
        .send_reply(&first, "@Tess Ray an answer", &[])
        .await
        .unwrap();
    let twins = id_of(&items.borrow(), &written[3].0).expect("the message for the twins");
    timeline.edit(&twins, "@Tess Ray after all").await.unwrap();
    timeline
        .send_file(Attachment {
            filename: "notes.txt".to_owned(),
            mime: "text/plain".to_owned(),
            bytes: b"a note".to_vec(),
            width: None,
            height: None,
            duration: None,
            caption: Some("@Tess Ray look at this".to_owned()),
            thumbnail: None,
            voice: None,
        })
        .await
        .unwrap();
    let sent = sent_contents(&lab, &token(&nia), &room, &nia_id, written.len() + 3).await;
    let answer = content_of(&sent, "@Tess Ray an answer");
    assert_eq!(points_at_tess(&answer), (true, true), "{answer:#}");
    let file = content_of(&sent, "@Tess Ray look at this");
    assert_eq!(file["msgtype"], "m.file", "{file:#}");
    assert_eq!(points_at_tess(&file), (true, true), "{file:#}");
    // The conversation has the words under the file with their formatting, the mention
    // among it, for the apps to draw as they draw a message's.
    let caption = wait_for(
        &mut items,
        "the file's words with their formatting",
        |items| {
            items.iter().find_map(|item| match item {
                TimelineItem::Event {
                    body:
                        EventBody::Media {
                            text,
                            html: Some(html),
                            ..
                        },
                    ..
                } if text == "@Tess Ray look at this" => Some(html.clone()),
                _ => None,
            })
        },
    )
    .await;
    assert!(
        caption.contains(&format!(
            "<a href=\"https://matrix.to/#/{tess_id}\">Tess Ray</a> look at this"
        )),
        "{caption}"
    );
    // The correction: its new words point at Tess, and so does the event itself, as she is
    // new among those meant.
    let edit = sent
        .iter()
        .find(|c| c["m.relates_to"]["rel_type"] == "m.replace")
        .unwrap_or_else(|| panic!("no correction among {sent:#?}"));
    assert_eq!(
        points_at_tess(&edit["m.new_content"]),
        (true, true),
        "{edit:#}"
    );
    assert_eq!(
        edit["m.mentions"]["user_ids"],
        serde_json::json!([tess_id.as_str()]),
        "{edit:#}"
    );
}

/// The contents of the messages `sender` sent in `room`, as the server has them, once there
/// are at least `count`. (Synapse may leave a message just sent out of `/messages` for a
/// moment: asked again until all are there.)
async fn sent_contents(
    lab: &str,
    token: &str,
    room: &str,
    sender: &str,
    count: usize,
) -> Vec<serde_json::Value> {
    let mut sent = Vec::new();
    for _ in 0..100 {
        let history: serde_json::Value = reqwest::Client::new()
            .get(format!(
                "{lab}/_matrix/client/v3/rooms/{room}/messages?dir=b&limit=50"
            ))
            .bearer_auth(token)
            .send()
            .await
            .expect("lab server reachable")
            .json()
            .await
            .expect("a JSON response");
        sent = history["chunk"]
            .as_array()
            .expect("events")
            .iter()
            .filter(|e| e["type"] == "m.room.message" && e["sender"] == sender)
            .map(|e| e["content"].clone())
            .collect();
        if sent.len() >= count {
            break;
        }
        tokio::time::sleep(Duration::from_millis(300)).await;
    }
    sent
}

/// The content among `sent` whose plain text is `body`.
fn content_of(sent: &[serde_json::Value], body: &str) -> serde_json::Value {
    sent.iter()
        .find(|c| c["body"] == body)
        .unwrap_or_else(|| panic!("{body:?} is not among {sent:#?}"))
        .clone()
}

/// Every event of the snapshot once: its ID if it has reached the server, else its item ID.
fn each_once(items: &[TimelineItem]) -> bool {
    let mut seen = std::collections::HashSet::new();
    items.iter().all(|item| match item {
        TimelineItem::Event { id, event_id, .. } => {
            seen.insert(event_id.clone().unwrap_or_else(|| id.clone()))
        }
        _ => true,
    })
}

/// A timeline that had to be built again (see `open_timeline`) carries on as if nothing had
/// happened: what was there is there once, and writing, answering and reacting still work.
/// So does one the SDK cleared: an answer begun before still goes.
#[tokio::test(flavor = "multi_thread")]
#[allow(clippy::too_many_lines)] // one story, told in order
async fn a_rebuilt_timeline_carries_on() {
    let Some(lab) = lab_url() else { return };
    let dir = tempfile::tempdir().unwrap();
    let store = StoreConfig {
        base: dir.path().to_str().unwrap().to_owned(),
        key: None,
    };
    let run = common::run();
    let (uma_name, vic_name) = (format!("uma{run}"), format!("vic{run}"));
    register(&lab, &uma_name, "uma-secret-1").await;
    let vic_id = register(&lab, &vic_name, "vic-secret-1").await;
    let (uma, _uma_sub, mut uma_rooms) = syncing(&store, &lab, &uma_name, "uma-secret-1").await;
    let (vic, _vic_sub, mut vic_rooms) = syncing(&store, &lab, &vic_name, "vic-secret-1").await;
    let room = uma
        .create_room(Some("Again"), &[vic_id.to_string()], true, None)
        .await
        .unwrap();
    wait_for(&mut vic_rooms, "vic's invitation", |rooms| {
        find(rooms, &room)
            .filter(|r| r.membership == Membership::Invited)
            .map(|_| ())
    })
    .await;
    vic.join_room(&room).await.unwrap();
    wait_for(&mut vic_rooms, "vic's client to know he joined", |rooms| {
        find(rooms, &room)
            .filter(|r| r.membership == Membership::Joined)
            .map(|_| ())
    })
    .await;
    wait_for(&mut uma_rooms, "vic in the room", |rooms| {
        find(rooms, &room)
            .filter(|r| r.member_count == 2)
            .map(|_| ())
    })
    .await;
    wait_until_reachable(&lab, &vic).await;

    let (on_items, mut uma_items) = channel::<Vec<TimelineItem>>();
    let uma_timeline = uma.open_timeline(&room, on_items).await.unwrap();
    uma_timeline.send_text("before the rebuild").await.unwrap();
    wait_for(&mut uma_items, "uma's first message sent", |i| {
        is_sent(i, "before the rebuild")
    })
    .await;

    // Vic's timeline is built again at its first update, which the next message brings.
    let (on_items, mut vic_items) = channel::<Vec<TimelineItem>>();
    let vic_timeline = vic
        .open_timeline_rebuilding_once(&room, on_items)
        .await
        .unwrap();
    uma_timeline.send_text("during the rebuild").await.unwrap();
    let during = wait_for(&mut vic_items, "both messages at vic, each once", |items| {
        (has_text(items, "before the rebuild").is_some() && each_once(items))
            .then(|| sent_message(items, "during the rebuild"))
            .flatten()
    })
    .await;

    // The handle Vic holds works on the new timeline: he answers, reacts and writes.
    vic_timeline
        .send_reply(&during, "after the rebuild", &[])
        .await
        .unwrap();
    vic_timeline.toggle_reaction(&during, "👍").await.unwrap();
    wait_for(
        &mut uma_items,
        "vic's answer and reaction at uma",
        |items| {
            (has_text(items, "after the rebuild").is_some()
                && reaction(items, "during the rebuild", "👍") == Some((1, false)))
            .then_some(())
        },
    )
    .await;
    uma_timeline.send_text("and on").await.unwrap();
    wait_for(&mut vic_items, "everything at vic, each once", |items| {
        (has_text(items, "and on").is_some()
            && is_sent(items, "after the rebuild").is_some()
            && each_once(items))
        .then_some(())
    })
    .await;

    // The SDK clears the timeline (as when its event cache is loaded anew from the store,
    // which another tab or the service worker wrote to): what comes back has new IDs, and
    // an older message may not come back at all for now. An answer begun before, which
    // holds the old ID, still goes, as an answer to that message.
    let old = wait_for(&mut vic_items, "the first message at vic", |items| {
        sent_message(items, "before the rebuild")
    })
    .await;
    vic.client()
        .event_cache()
        .expect("an event cache")
        .clear_all_rooms()
        .await
        .unwrap();
    wait_for(
        &mut vic_items,
        "the old ID gone from vic's timeline",
        |items| {
            (!items
                .iter()
                .any(|item| matches!(item, TimelineItem::Event { id, .. } if *id == old)))
            .then_some(())
        },
    )
    .await;
    vic_timeline
        .send_reply(&old, "answered by its old ID", &[])
        .await
        .unwrap();
    wait_for(
        &mut uma_items,
        "vic's answer to the first message, at uma",
        |items| {
            let first = items.iter().find_map(|item| match item {
                TimelineItem::Event { event_id, .. }
                    if text_of(item) == Some("before the rebuild") =>
                {
                    event_id.clone()
                }
                _ => None,
            })?;
            items
                .iter()
                .any(|item| {
                    matches!(item, TimelineItem::Event { reply_to: Some(to), .. }
                    if text_of(item) == Some("answered by its old ID") && to.event_id == first)
                })
                .then_some(())
        },
    )
    .await;
}

/// A callback, and everything it has been called with so far.
/// The texts of the announcements so far, with `(invitation)` for an invitation.
fn announced(announcements: &[Announcement]) -> Vec<&str> {
    announcements
        .iter()
        .map(|n| {
            if n.is_invitation {
                "(invitation)"
            } else {
                n.text.as_str()
            }
        })
        .collect()
}

/// What a device announces: invitations and messages that arrive while it runs, readable
/// even when a message was there before its key. Not what the user wrote on another
/// device, and nothing from before the device started.
#[tokio::test(flavor = "multi_thread")]
#[allow(clippy::too_many_lines)] // one story, told in order
async fn announcements() {
    let Some(lab) = lab_url() else { return };
    let dir = tempfile::tempdir().unwrap();
    let store = StoreConfig {
        base: dir.path().to_str().unwrap().to_owned(),
        key: None,
    };
    let run = common::run();
    let (wes_name, xan_name) = (format!("wes{run}"), format!("xan{run}"));
    let wes_id = register(&lab, &wes_name, "wes-secret-1").await;
    let xan_id = register(&lab, &xan_name, "xan-secret-1").await;
    let (wes, _wes_sub, mut wes_rooms) = syncing(&store, &lab, &wes_name, "wes-secret-1").await;
    let (xan, _xan_sub, mut xan_rooms) = syncing(&store, &lab, &xan_name, "xan-secret-1").await;
    let (on_announcement, mut xan_news) = collecting::<Announcement>();
    let _xan_news_sub = xan.subscribe_announcements(on_announcement);

    // An invitation is announced, with who it is from.
    let room = wes
        .create_room(Some("Plans"), &[xan_id.to_string()], true, None)
        .await
        .unwrap();
    let invitation = wait_for(&mut xan_news, "xan's invitation announced", |news| {
        news.first().cloned()
    })
    .await;
    assert!(invitation.is_invitation, "{invitation:?}");
    assert_eq!(invitation.room_id, room);
    assert_eq!(invitation.sender.user_id, wes_id.as_str());
    assert_eq!(invitation.event_id, None);

    xan.join_room(&room).await.unwrap();
    wait_for(&mut wes_rooms, "xan in the room", |rooms| {
        find(rooms, &room)
            .filter(|r| r.member_count == 2)
            .map(|_| ())
    })
    .await;
    wait_for(
        &mut xan_rooms,
        "xan's client to know they joined",
        |rooms| {
            find(rooms, &room)
                .filter(|r| r.membership == Membership::Joined)
                .map(|_| ())
        },
    )
    .await;

    // (Once wes can encrypt for xan's device at all.)
    wait_until_reachable(&lab, &xan).await;
    wait_until_known(&wes, &xan).await;

    // The first message of a room comes with a new key, on another connection than the
    // message itself. Whichever is first, the announcement says what the message says.
    let (on_items, mut wes_items) = channel::<Vec<TimelineItem>>();
    let wes_timeline = wes.open_timeline(&room, on_items).await.unwrap();
    wes_timeline.send_text("lunch at one?").await.unwrap();
    let message = wait_for(&mut xan_news, "wes's message announced", |news| {
        news.get(1).cloned()
    })
    .await;
    assert_eq!(message.text, "lunch at one?");
    assert!(!message.is_invitation && !message.is_mention, "{message:?}");
    assert_eq!(message.room_id, room);
    assert_eq!(message.room_name, "Plans");
    assert_eq!(message.sender.user_id, wes_id.as_str());
    assert!(message.event_id.is_some());

    // A second device of xan starts now. What happened before is not news to it.
    let (tablet, _tablet_sub, mut tablet_rooms) =
        syncing(&store, &lab, &xan_name, "xan-secret-1").await;
    let (on_announcement, mut tablet_news) = collecting::<Announcement>();
    let _tablet_news_sub = tablet.subscribe_announcements(on_announcement);
    wait_for(
        &mut tablet_rooms,
        "the room on xan's second device",
        |rooms| {
            find(rooms, &room)
                .filter(|r| r.membership == Membership::Joined)
                .map(|_| ())
        },
    )
    .await;
    wait_until_reachable(&lab, &tablet).await;
    wait_until_known(&wes, &tablet).await;

    // What xan writes on one device is not announced on the other.
    let (on_items, mut xan_items) = channel::<Vec<TimelineItem>>();
    let xan_timeline = xan.open_timeline(&room, on_items).await.unwrap();
    xan_timeline.send_text("on my way").await.unwrap();
    wait_for(&mut wes_items, "xan's answer at wes", |items| {
        has_text(items, "on my way")
    })
    .await;
    wes_timeline.send_text("bring the map").await.unwrap();
    wait_for(&mut xan_items, "wes's second message at xan", |items| {
        has_text(items, "bring the map")
    })
    .await;
    let on_second = wait_for(&mut tablet_news, "news on xan's second device", |news| {
        (!news.is_empty()).then(|| news.clone())
    })
    .await;
    assert_eq!(announced(&on_second), ["bring the map"]);
    let on_first = wait_for(&mut xan_news, "three announcements at xan", |news| {
        (news.len() >= 3).then(|| news.clone())
    })
    .await;
    assert_eq!(
        announced(&on_first),
        ["(invitation)", "lunch at one?", "bring the map"]
    );
}

/// Who has read up to which message, as the timeline of an item says it.
fn read_by<'a>(items: &'a [TimelineItem], message: &str) -> Option<Vec<&'a str>> {
    items.iter().find_map(|item| match item {
        TimelineItem::Event { read_by, .. } if text_of(item) == Some(message) => {
            Some(read_by.iter().map(|r| r.person.user_id.as_str()).collect())
        }
        _ => None,
    })
}

/// Typing kept to oneself (`Privacy::typing_notices` off): the other sees nothing however
/// much is typed, and the choice is the account's, kept on the server: a second session of
/// the account, made later, has it too. Switched on again, the other sees the typing.
#[tokio::test(flavor = "multi_thread")]
async fn typing_kept_to_oneself_is_not_sent() {
    let Some(lab) = lab_url() else { return };
    let dir = tempfile::tempdir().unwrap();
    let store = StoreConfig {
        base: dir.path().to_str().unwrap().to_owned(),
        key: None,
    };
    let run = common::run();
    let (dewi_name, ezra_name) = (format!("dewi{run}"), format!("ezra{run}"));
    register(&lab, &dewi_name, "dewi-secret-1").await;
    let ezra_id = register(&lab, &ezra_name, "ezra-secret-1").await;
    let (dewi, _dewi_sub, _dewi_rooms) = syncing(&store, &lab, &dewi_name, "dewi-secret-1").await;
    let (ezra, _ezra_sub, mut ezra_rooms) =
        syncing(&store, &lab, &ezra_name, "ezra-secret-1").await;
    let room = dewi
        .create_room(Some("Quiet keys"), &[ezra_id.to_string()], true, None)
        .await
        .unwrap();
    wait_for(&mut ezra_rooms, "ezra's invitation", |rooms| {
        find(rooms, &room).map(|_| ())
    })
    .await;
    ezra.join_room(&room).await.unwrap();
    wait_for(
        &mut ezra_rooms,
        "ezra's client to know he joined",
        |rooms| {
            find(rooms, &room)
                .filter(|r| r.membership == Membership::Joined)
                .map(|_| ())
        },
    )
    .await;
    wait_until_known(&dewi, &ezra).await;
    let (on_typing, mut typing_at_dewi) = channel::<Vec<Person>>();
    let _dewi_typing = dewi.subscribe_typing(&room, on_typing).unwrap();

    assert!(ezra.privacy().await.typing_notices);
    let quiet = Privacy {
        typing_notices: false,
        ..Privacy::default()
    };
    ezra.set_privacy(quiet).await.unwrap();
    assert_eq!(ezra.privacy().await, quiet);
    // Another session of the account, signed in after the change, finds it on the server.
    let later = tempfile::tempdir().unwrap();
    let later = StoreConfig {
        base: later.path().to_str().unwrap().to_owned(),
        key: None,
    };
    let (again, _again_sub, _again_rooms) =
        syncing(&later, &lab, &ezra_name, "ezra-secret-1").await;
    let mut kept = again.privacy().await;
    for _ in 0..100 {
        if !kept.typing_notices {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
        kept = again.privacy().await;
    }
    assert_eq!(kept, quiet, "the choice is the account's");

    // Typing, again and again: nothing reaches Dewi.
    for _ in 0..4 {
        ezra.set_typing(&room, true).await.unwrap();
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
    tokio::time::sleep(Duration::from_secs(2)).await;
    assert!(
        typing_at_dewi.borrow_and_update().is_empty(),
        "typing was sent while kept to oneself"
    );
    ezra.set_typing(&room, false).await.unwrap();

    // Switched on again: Dewi sees him typing.
    ezra.set_privacy(Privacy::default()).await.unwrap();
    ezra.set_typing(&room, true).await.unwrap();
    let typing = wait_for(&mut typing_at_dewi, "ezra typing, at dewi", |people| {
        people.first().cloned()
    })
    .await;
    assert_eq!(typing.user_id, ezra_id.as_str());
}

/// Seeing that the other is typing, and how far they have read.
#[tokio::test(flavor = "multi_thread")]
#[allow(clippy::too_many_lines)] // one story, told in order
async fn typing_and_read_receipts() {
    let Some(lab) = lab_url() else { return };
    let dir = tempfile::tempdir().unwrap();
    let store = StoreConfig {
        base: dir.path().to_str().unwrap().to_owned(),
        key: None,
    };
    let run = common::run();
    let (yara_name, zed_name) = (format!("yara{run}"), format!("zed{run}"));
    let yara_id = register(&lab, &yara_name, "yara-secret-1").await;
    let zed_id = register(&lab, &zed_name, "zed-secret-1").await;
    let (yara, _yara_sub, mut yara_rooms) =
        syncing(&store, &lab, &yara_name, "yara-secret-1").await;
    let (zed, _zed_sub, mut zed_rooms) = syncing(&store, &lab, &zed_name, "zed-secret-1").await;
    zed.set_display_name("Zed Zeeman").await.unwrap();
    let room = yara
        .create_room(Some("Signals"), &[zed_id.to_string()], true, None)
        .await
        .unwrap();
    wait_for(&mut zed_rooms, "zed's invitation", |rooms| {
        find(rooms, &room)
            .filter(|r| r.membership == Membership::Invited)
            .map(|_| ())
    })
    .await;
    zed.join_room(&room).await.unwrap();
    wait_for(&mut zed_rooms, "zed's client to know he joined", |rooms| {
        find(rooms, &room)
            .filter(|r| r.membership == Membership::Joined)
            .map(|_| ())
    })
    .await;
    wait_for(&mut yara_rooms, "zed in the room", |rooms| {
        find(rooms, &room)
            .filter(|r| r.member_count == 2)
            .map(|_| ())
    })
    .await;
    wait_until_reachable(&lab, &zed).await;

    let (on_items, mut yara_items) = channel::<Vec<TimelineItem>>();
    let yara_timeline = yara.open_timeline(&room, on_items).await.unwrap();
    let (on_items, mut zed_items) = channel::<Vec<TimelineItem>>();
    let zed_timeline = zed.open_timeline(&room, on_items).await.unwrap();
    let (on_typing, mut typing_at_yara) = channel::<Vec<Person>>();
    let _yara_typing = yara.subscribe_typing(&room, on_typing).unwrap();
    let (on_typing, mut typing_at_zed) = channel::<Vec<Person>>();
    let _zed_typing = zed.subscribe_typing(&room, on_typing).unwrap();

    // Zed starts to write: Yara sees that, with his name, and he does not see himself.
    zed.set_typing(&room, true).await.unwrap();
    let typing = wait_for(&mut typing_at_yara, "zed typing, at yara", |people| {
        people.first().cloned()
    })
    .await;
    assert_eq!(typing.user_id, zed_id.as_str());
    assert_eq!(typing.display_name.as_deref(), Some("Zed Zeeman"));
    zed.set_typing(&room, false).await.unwrap();
    wait_for(&mut typing_at_yara, "zed no longer typing", |people| {
        people.is_empty().then_some(())
    })
    .await;
    assert!(typing_at_zed.borrow_and_update().is_empty());

    // Zed reads Yara's first message, then her second: his mark moves along.
    yara_timeline.send_text("one").await.unwrap();
    wait_for(&mut zed_items, "the first message at zed", |items| {
        has_text(items, "one")
    })
    .await;
    zed_timeline.mark_as_read().await.unwrap();
    wait_for(&mut yara_items, "zed has read the first message", |items| {
        (read_by(items, "one")? == [zed_id.as_str()]).then_some(())
    })
    .await;
    yara_timeline.send_text("two").await.unwrap();
    wait_for(&mut zed_items, "the second message at zed", |items| {
        has_text(items, "two")
    })
    .await;
    zed_timeline.mark_as_read().await.unwrap();
    let items = wait_for(&mut yara_items, "zed has read the second", |items| {
        (read_by(items, "two")? == [zed_id.as_str()]).then(|| items.clone())
    })
    .await;
    assert_eq!(read_by(&items, "one"), Some(vec![]));
    let name = items.iter().find_map(|item| match item {
        TimelineItem::Event { read_by, .. } => read_by.first()?.person.display_name.clone(),
        _ => None,
    });
    assert_eq!(name.as_deref(), Some("Zed Zeeman"));

    // Writing a message is reading up to it: Zed has come as far as his own message, and
    // is shown there, as in Element. Yara is never shown as a reader to herself.
    zed_timeline.send_text("three").await.unwrap();
    wait_for(&mut yara_items, "zed's message at yara", |items| {
        (read_by(items, "two")?.is_empty() && read_by(items, "three")? == [zed_id.as_str()])
            .then_some(())
    })
    .await;
    yara_timeline.mark_as_read().await.unwrap();
    wait_for(&mut zed_items, "yara has read zed's message", |items| {
        (read_by(items, "three")? == [yara_id.as_str()]).then_some(())
    })
    .await;
}

/// Who read a message, and when: each reader with the time their receipt gives, the latest
/// first, as Element X lists them ("Read by").
#[tokio::test(flavor = "multi_thread")]
async fn readers_say_when_they_read() {
    let Some(lab) = lab_url() else { return };
    let dir = tempfile::tempdir().unwrap();
    let store = StoreConfig {
        base: dir.path().to_str().unwrap().to_owned(),
        key: None,
    };
    let run = common::run();
    let (ina_name, ole_name, pam_name) = (
        format!("ina{run}"),
        format!("ole{run}"),
        format!("pam{run}"),
    );
    register(&lab, &ina_name, "ina-secret-1").await;
    let ole_id = register(&lab, &ole_name, "ole-secret-1").await;
    let pam_id = register(&lab, &pam_name, "pam-secret-1").await;
    let (ina, _ina_sub, mut ina_rooms) = syncing(&store, &lab, &ina_name, "ina-secret-1").await;
    let (ole, _ole_sub, mut ole_rooms) = syncing(&store, &lab, &ole_name, "ole-secret-1").await;
    let (pam, _pam_sub, mut pam_rooms) = syncing(&store, &lab, &pam_name, "pam-secret-1").await;
    let room = ina
        .create_room(
            Some("Receipts"),
            &[ole_id.to_string(), pam_id.to_string()],
            false,
            None,
        )
        .await
        .unwrap();
    for (who, rooms) in [(&ole, &mut ole_rooms), (&pam, &mut pam_rooms)] {
        wait_for(rooms, "the invitation", |rooms| {
            find(rooms, &room).map(|_| ())
        })
        .await;
        who.join_room(&room).await.unwrap();
    }
    wait_for(&mut ina_rooms, "both in the room", |rooms| {
        find(rooms, &room)
            .filter(|r| r.member_count == 3)
            .map(|_| ())
    })
    .await;
    let (on_items, mut ina_items) = channel::<Vec<TimelineItem>>();
    let ina_timeline = ina.open_timeline(&room, on_items).await.unwrap();
    let (on_items, mut ole_items) = channel::<Vec<TimelineItem>>();
    let ole_timeline = ole.open_timeline(&room, on_items).await.unwrap();
    let (on_items, mut pam_items) = channel::<Vec<TimelineItem>>();
    let pam_timeline = pam.open_timeline(&room, on_items).await.unwrap();

    let now = || {
        u64::try_from(
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_millis(),
        )
        .unwrap()
    };
    ina_timeline.send_text("glaze at ten").await.unwrap();
    wait_for(&mut ole_items, "the message at ole", |items| {
        has_text(items, "glaze at ten")
    })
    .await;
    wait_for(&mut pam_items, "the message at pam", |items| {
        has_text(items, "glaze at ten")
    })
    .await;
    // Ole reads it first, Pam a moment later.
    let before = now();
    ole_timeline.mark_as_read().await.unwrap();
    wait_for(&mut ina_items, "ole has read it", |items| {
        (read_by(items, "glaze at ten")? == [ole_id.as_str()]).then_some(())
    })
    .await;
    tokio::time::sleep(Duration::from_millis(1500)).await;
    pam_timeline.mark_as_read().await.unwrap();
    let items = wait_for(&mut ina_items, "pam has read it too", |items| {
        (read_by(items, "glaze at ten")?.len() == 2).then(|| items.clone())
    })
    .await;
    let after = now();
    // The latest first: Pam, then Ole.
    assert_eq!(
        read_by(&items, "glaze at ten"),
        Some(vec![pam_id.as_str(), ole_id.as_str()])
    );
    let readers = items
        .iter()
        .find_map(|item| match item {
            TimelineItem::Event { read_by, .. } if text_of(item) == Some("glaze at ten") => {
                Some(read_by.clone())
            }
            _ => None,
        })
        .unwrap();
    let pam_at = readers[0].timestamp.expect("pam's receipt has a time");
    let ole_at = readers[1].timestamp.expect("ole's receipt has a time");
    assert!(pam_at > ole_at, "pam read at {pam_at}, ole at {ole_at}");
    // When they read it, by the server's clock, which is this machine's (a second's leeway).
    for at in [ole_at, pam_at] {
        assert!(
            at + 1000 >= before && at <= after + 1000,
            "read at {at}, between {before} and {after}"
        );
    }
}

/// Kept to oneself: with read receipts off, how far one has read goes to one's own devices
/// alone (the room is read all the same), and with presence off, one is offline to others.
/// Switched back on, both go out again.
#[tokio::test(flavor = "multi_thread")]
async fn read_receipts_and_presence_are_kept_to_oneself() {
    let Some(lab) = lab_url() else { return };
    let dir = tempfile::tempdir().unwrap();
    let store = StoreConfig {
        base: dir.path().to_str().unwrap().to_owned(),
        key: None,
    };
    let run = common::run();
    let (joep_name, lieke_name) = (format!("joep{run}"), format!("lieke{run}"));
    let joep_id = register(&lab, &joep_name, "joep-secret-1").await;
    let lieke_id = register(&lab, &lieke_name, "lieke-secret-1").await;
    let (joep, _joep_sub, mut joep_rooms) =
        syncing(&store, &lab, &joep_name, "joep-secret-1").await;
    let (lieke, _lieke_sub, mut lieke_rooms) =
        syncing(&store, &lab, &lieke_name, "lieke-secret-1").await;
    let room = lieke
        .create_room(Some("Quiet"), &[joep_id.to_string()], true, None)
        .await
        .unwrap();
    wait_for(&mut joep_rooms, "joep's invitation", |rooms| {
        find(rooms, &room).map(|_| ())
    })
    .await;
    joep.join_room(&room).await.unwrap();
    wait_for(&mut lieke_rooms, "joep in the room", |rooms| {
        find(rooms, &room)
            .filter(|r| r.member_count == 2)
            .map(|_| ())
    })
    .await;
    wait_until_known(&lieke, &joep).await;
    let (on_items, mut lieke_items) = channel::<Vec<TimelineItem>>();
    let lieke_timeline = lieke.open_timeline(&room, on_items).await.unwrap();
    let (on_items, mut joep_items) = channel::<Vec<TimelineItem>>();
    let joep_timeline = joep.open_timeline(&room, on_items).await.unwrap();

    assert_eq!(joep.privacy().await, Privacy::default());
    let quiet = Privacy {
        read_receipts: false,
        presence: false,
        typing_notices: true,
    };
    joep.set_privacy(quiet).await.unwrap();
    assert_eq!(joep.privacy().await, quiet);

    // Read privately: the room is read, and Lieke is not told.
    lieke_timeline.send_text("one").await.unwrap();
    wait_for(&mut joep_items, "the first message at joep", |items| {
        has_text(items, "one")
    })
    .await;
    joep_timeline.mark_as_read().await.unwrap();
    wait_for(&mut joep_rooms, "the room read, at joep", |rooms| {
        find(rooms, &room)
            .filter(|r| r.unread_messages == 0)
            .map(|_| ())
    })
    .await;
    tokio::time::sleep(Duration::from_secs(2)).await;
    assert_eq!(
        read_by(&lieke_items.borrow_and_update(), "one"),
        Some(vec![]),
        "a private receipt was shown"
    );

    // Offline to others, whatever he does: at once on asaroton; Synapse can take up to a
    // minute (privacy.rs says why).
    let mut seen = None;
    for _ in 0..300 {
        seen = lieke.presence_of(joep_id.as_str()).await.unwrap();
        if matches!(seen, Some(Presence::Offline { .. })) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
    assert!(matches!(seen, Some(Presence::Offline { .. })), "{seen:?}");

    // Switched back on: his next receipt is seen, and so is he.
    joep.set_privacy(Privacy::default()).await.unwrap();
    lieke_timeline.send_text("two").await.unwrap();
    wait_for(&mut joep_items, "the second message at joep", |items| {
        has_text(items, "two")
    })
    .await;
    joep_timeline.mark_as_read().await.unwrap();
    wait_for(&mut lieke_items, "joep has read the second", |items| {
        (read_by(items, "two")? == [joep_id.as_str()]).then_some(())
    })
    .await;
    for _ in 0..50 {
        seen = lieke.presence_of(joep_id.as_str()).await.unwrap();
        if matches!(seen, Some(Presence::Online)) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
    assert_eq!(seen, Some(Presence::Online));
    // Someone the server will not tell of: no presence, and no error.
    assert_eq!(
        lieke
            .presence_of(&format!("@nobody{run}:{}", lieke_id.server_name()))
            .await
            .unwrap(),
        None
    );
}

/// A status of one's own (MSC4426): set, read by someone in a room with one (and by
/// oneself), changed, and taken away. Where the server sends profiles along with sync
/// (asaroton), the change is told of, and a status that was not there is asked for again
/// then; elsewhere it is asked for, and one that was not there only after ten minutes
/// (`faults.rs` counts that): here the core is told to forget that sooner.
#[tokio::test(flavor = "multi_thread")]
async fn a_status_is_set_seen_and_taken_away() {
    let Some(lab) = lab_url() else { return };
    let dir = tempfile::tempdir().unwrap();
    let store = StoreConfig {
        base: dir.path().to_str().unwrap().to_owned(),
        key: None,
    };
    let run = common::run();
    let (mies_name, noud_name) = (format!("mieke{run}"), format!("noud{run}"));
    let mies_id = register(&lab, &mies_name, "mieke-secret-1").await;
    let noud_id = register(&lab, &noud_name, "noud-secret-1").await;
    let (mies, _mies_sub, _mies_rooms) = syncing(&store, &lab, &mies_name, "mieke-secret-1").await;
    let (noud, _noud_sub, mut noud_rooms) =
        syncing(&store, &lab, &noud_name, "noud-secret-1").await;
    let room = mies
        .create_room(Some("Studio"), &[noud_id.to_string()], true, None)
        .await
        .unwrap();
    wait_for(&mut noud_rooms, "noud's invitation", |rooms| {
        find(rooms, &room).map(|_| ())
    })
    .await;
    noud.join_room(&room).await.unwrap();
    wait_until_known(&mies, &noud).await;
    let (on_change, mut changed) = channel::<Vec<String>>();
    let _changes = noud.subscribe_profile_changes(on_change);

    assert_eq!(noud.status_of(mies_id.as_str()).await.unwrap(), None);
    let holiday = Status {
        emoji: "🌴".to_owned(),
        text: "On holiday until the 23rd".to_owned(),
    };
    assert!(matches!(
        mies.set_status(Some(Status {
            emoji: "Bill".to_owned(),
            text: "x".to_owned()
        }))
        .await,
        Err(smaltino_core::Error::StatusShape)
    ));
    mies.set_status(Some(holiday.clone())).await.unwrap();
    let ask = |want: Option<Status>| {
        let noud = &noud;
        let mies_id = &mies_id;
        let told = lab.contains("38008");
        async move {
            for _ in 0..100 {
                if !told {
                    noud.ask_statuses_again();
                }
                if noud.status_of(mies_id.as_str()).await.unwrap() == want {
                    return;
                }
                tokio::time::sleep(Duration::from_millis(200)).await;
            }
            panic!("noud never saw {want:?}");
        }
    };
    ask(Some(holiday.clone())).await;
    assert_eq!(
        mies.status_of(mies_id.as_str()).await.unwrap(),
        Some(holiday)
    );
    if lab.contains("38008") {
        // asaroton sends profiles along: the change was told of.
        wait_for(&mut changed, "mies's change told of", |users| {
            users.contains(&mies_id.to_string()).then_some(())
        })
        .await;
    }

    let meeting = Status {
        emoji: String::new(),
        text: "In a meeting".to_owned(),
    };
    mies.set_status(Some(meeting.clone())).await.unwrap();
    ask(Some(meeting)).await;
    mies.set_status(None).await.unwrap();
    ask(None).await;
}

/// Knocking: in a room anyone may ask to join, someone asks, with why; one who may invite
/// sees it and lets them in, and they join. Another is refused, asks again, and withdraws.
#[tokio::test(flavor = "multi_thread")]
#[allow(clippy::too_many_lines)] // one story, told in order
async fn asking_to_join_is_let_in_refused_or_withdrawn() {
    let Some(lab) = lab_url() else { return };
    let dir = tempfile::tempdir().unwrap();
    let store = StoreConfig {
        base: dir.path().to_str().unwrap().to_owned(),
        key: None,
    };
    let run = common::run();
    let (host_name, guest_name, other_name) = (
        format!("roos{run}"),
        format!("siem{run}"),
        format!("tijn{run}"),
    );
    register(&lab, &host_name, "roos-secret-1").await;
    let guest_id = register(&lab, &guest_name, "siem-secret-1").await;
    let other_id = register(&lab, &other_name, "tijn-secret-1").await;
    let (host, _host_sub, _host_rooms) = syncing(&store, &lab, &host_name, "roos-secret-1").await;
    let (guest, _guest_sub, mut guest_rooms) =
        syncing(&store, &lab, &guest_name, "siem-secret-1").await;
    let (other, _other_sub, mut other_rooms) =
        syncing(&store, &lab, &other_name, "tijn-secret-1").await;
    let room = host
        .create_room(Some("Glaze course"), &[], false, None)
        .await
        .unwrap();
    // Its details say so too, as its info offers who asks to join from them.
    let (on_details, mut host_details) = channel::<Option<RoomDetails>>();
    let _host_details = host
        .subscribe_room_details(&room, Box::new(move |d| on_details(Some(d))))
        .unwrap();
    wait_for(&mut host_details, "a room anyone may join, first", |d| {
        d.as_ref()
            .filter(|d| d.joining == Joining::Invited && d.can_invite)
            .map(|_| ())
    })
    .await;
    host.set_joining(&room, Joining::Asking).await.unwrap();
    wait_for(&mut host_details, "a room anyone may ask to join", |d| {
        d.as_ref()
            .filter(|d| d.joining == Joining::Asking)
            .map(|_| ())
    })
    .await;
    let (on_requests, mut requests) = channel::<Vec<smaltino_core::JoinRequest>>();
    let watching = host.subscribe_join_requests(&room, on_requests).unwrap();

    // Siem asks, and says why; he has asked, not joined.
    assert_eq!(
        guest
            .knock(&room, Some("  for the course  ".to_owned()))
            .await
            .unwrap(),
        room
    );
    wait_for(
        &mut guest_rooms,
        "the room asked to join, at siem",
        |rooms| {
            find(rooms, &room)
                .filter(|r| r.membership == Membership::Knocked && r.name == "Glaze course")
                .map(|_| ())
        },
    )
    .await;
    let asked = wait_for(&mut requests, "siem's request at roos", |now| {
        now.iter().find(|r| r.user_id == guest_id.as_str()).cloned()
    })
    .await;
    assert_eq!(asked.reason.as_deref(), Some("for the course"));

    // Let in: an invitation, which he takes up.
    host.answer_join_request(&room, guest_id.as_str(), true, None)
        .await
        .unwrap();
    wait_for(&mut guest_rooms, "siem invited", |rooms| {
        find(rooms, &room)
            .filter(|r| r.membership == Membership::Invited)
            .map(|_| ())
    })
    .await;
    guest.join_room(&room).await.unwrap();
    wait_for(&mut requests, "no request left", |now| {
        now.is_empty().then_some(())
    })
    .await;

    // Tijn asks and is refused; asks again, and withdraws.
    other.knock(&room, None).await.unwrap();
    wait_for(&mut requests, "tijn's request", |now| {
        now.iter()
            .any(|r| r.user_id == other_id.as_str() && r.reason.is_none())
            .then_some(())
    })
    .await;
    // Returning to the room must show the pending request before another member event arrives.
    drop(watching);
    let (on_requests, mut requests) = channel::<Vec<smaltino_core::JoinRequest>>();
    let _watching = host.subscribe_join_requests(&room, on_requests).unwrap();
    wait_for(&mut requests, "the pending request on reopening", |now| {
        now.iter()
            .any(|r| r.user_id == other_id.as_str())
            .then_some(())
    })
    .await;
    // A sync gap marks the local membership incomplete. Refresh on the next room update,
    // even if nobody knocks again while the member list is being recovered.
    let room_id = matrix_sdk::ruma::RoomId::parse(&room).unwrap();
    let host_room = host.client().get_room(&room_id).unwrap();
    // Marked under the store's lock, as a gappy sync marks it. The SDK's own writers of the
    // room's info (a sync, its latest event, its read receipts) hold that lock from taking
    // a copy of the info to setting it again; a mark made beside one was put back by it, no
    // refresh was due, and this waited in vain (once in a full check, 2026-12-19).
    host_room
        .update_room_info(|mut info| {
            info.mark_members_missing();
            (info, matrix_sdk_base::RoomInfoNotableUpdateReasons::empty())
        })
        .await;
    guest.set_typing(&room, true).await.unwrap();
    wait_for(
        &mut requests,
        "the pending request after a sync gap",
        |now| {
            (host_room.are_members_synced() && now.iter().any(|r| r.user_id == other_id.as_str()))
                .then_some(())
        },
    )
    .await;
    host.answer_join_request(&room, other_id.as_str(), false, Some("full".to_owned()))
        .await
        .unwrap();
    wait_for(&mut other_rooms, "tijn refused", |rooms| {
        find(rooms, &room)
            .is_none_or(|r| r.membership == Membership::Left)
            .then_some(())
    })
    .await;
    wait_for(&mut requests, "the refusal at roos", |now| {
        now.is_empty().then_some(())
    })
    .await;
    other.knock(&room, None).await.unwrap();
    wait_for(&mut requests, "tijn asking again", |now| {
        (!now.is_empty()).then_some(())
    })
    .await;
    wait_for(&mut other_rooms, "asked again, at tijn", |rooms| {
        find(rooms, &room)
            .filter(|r| r.membership == Membership::Knocked)
            .map(|_| ())
    })
    .await;
    other.leave_room(&room).await.unwrap();
    wait_for(&mut requests, "the request withdrawn", |now| {
        now.is_empty().then_some(())
    })
    .await;
    // A room that takes no requests: asking is refused.
    let closed = host
        .create_room(Some("Closed"), &[], false, None)
        .await
        .unwrap();
    assert!(other.knock(&closed, None).await.is_err());
}

/// A room upgraded: an admin sees that a newer version is to be had, and upgrades; the new
/// room says which it replaced, the old one which replaced it; another member follows the
/// way to the new room and is in it. Who may not upgrade is not offered it.
#[tokio::test(flavor = "multi_thread")]
async fn a_room_is_upgraded_and_followed() {
    use matrix_sdk::ruma::{RoomVersionId, api::client::room::create_room};

    let Some(lab) = lab_url() else { return };
    let dir = tempfile::tempdir().unwrap();
    let store = StoreConfig {
        base: dir.path().to_str().unwrap().to_owned(),
        key: None,
    };
    let run = common::run();
    let (host_name, guest_name) = (format!("vos{run}"), format!("wim{run}"));
    register(&lab, &host_name, "vos-secret-1").await;
    let guest_id = register(&lab, &guest_name, "wim-secret-1").await;
    let (host, _host_sub, mut host_rooms) = syncing(&store, &lab, &host_name, "vos-secret-1").await;
    let (guest, _guest_sub, mut guest_rooms) =
        syncing(&store, &lab, &guest_name, "wim-secret-1").await;
    let mut request = create_room::v3::Request::new();
    request.name = Some("Old kiln".to_owned());
    request.room_version = Some(RoomVersionId::V11);
    request.invite = vec![guest_id.clone()];
    let old = host
        .client()
        .create_room(request)
        .await
        .unwrap()
        .room_id()
        .to_string();
    wait_for(&mut guest_rooms, "wim's invitation", |rooms| {
        find(rooms, &old).map(|_| ())
    })
    .await;
    guest.join_room(&old).await.unwrap();
    wait_for(&mut host_rooms, "wim in the old room", |rooms| {
        find(rooms, &old)
            .filter(|r| r.member_count == 2)
            .map(|_| ())
    })
    .await;

    let settings = host.room_settings(&old).await.unwrap();
    assert_eq!(settings.version.as_deref(), Some("11"));
    assert_eq!(settings.upgrade_to.as_deref(), Some("12"));
    assert!(settings.may_upgrade);
    assert!(!guest.room_settings(&old).await.unwrap().may_upgrade);
    assert!(matches!(
        guest.follow_upgrade(&old).await,
        Err(smaltino_core::Error::NotReplaced)
    ));

    let new = host.upgrade_room(&old).await.unwrap();
    assert_ne!(new, old);
    wait_for(&mut host_rooms, "both rooms, linked, at vos", |rooms| {
        let was = find(rooms, &old)?;
        let now = find(rooms, &new)?;
        (was.replaced_by.as_deref() == Some(new.as_str())
            && now.replaces.as_deref() == Some(old.as_str()))
        .then_some(())
    })
    .await;
    let settings = host.room_settings(&new).await.unwrap();
    assert_eq!(settings.version.as_deref(), Some("12"));
    assert_eq!(settings.upgrade_to, None);
    assert!(!host.room_settings(&old).await.unwrap().may_upgrade);

    // Wim follows the way to the new room.
    wait_for(&mut guest_rooms, "the old room replaced, at wim", |rooms| {
        (find(rooms, &old)?.replaced_by.as_deref() == Some(new.as_str())).then_some(())
    })
    .await;
    assert_eq!(guest.follow_upgrade(&old).await.unwrap(), new);
    wait_for(&mut guest_rooms, "wim in the new room", |rooms| {
        find(rooms, &new)
            .filter(|r| r.membership == Membership::Joined)
            .map(|_| ())
    })
    .await;
    // Followed again, it is where he is already.
    assert_eq!(guest.follow_upgrade(&old).await.unwrap(), new);
}

/// A room that says it replaced another, which was never upgraded to it, is not taken at
/// its word: anyone can make a room that names any other as the one it replaced (in its
/// `m.room.create`), and the old room said otherwise, or nothing (GHSA-m6c8-98f4-75rr, an
/// advisory of Element's). Only the old room's own note (`m.room.tombstone`) links them.
#[tokio::test(flavor = "multi_thread")]
async fn a_room_that_claims_to_replace_another_is_not_believed() {
    use matrix_sdk::ruma::{api::client::room::create_room, serde::Raw};

    let Some(lab) = lab_url() else { return };
    let dir = tempfile::tempdir().unwrap();
    let store = StoreConfig {
        base: dir.path().to_str().unwrap().to_owned(),
        key: None,
    };
    let run = common::run();
    let (host_name, guest_name) = (format!("joris{run}"), format!("bart{run}"));
    register(&lab, &host_name, "joris-secret-1").await;
    let guest_id = register(&lab, &guest_name, "bart-secret-1").await;
    let (host, _host_sub, _host_rooms) = syncing(&store, &lab, &host_name, "joris-secret-1").await;
    let (guest, _guest_sub, mut guest_rooms) =
        syncing(&store, &lab, &guest_name, "bart-secret-1").await;
    let create = |name: &str, content: Option<String>| {
        let mut request = create_room::v3::Request::new();
        request.name = Some(name.to_owned());
        request.invite = vec![guest_id.clone()];
        request.creation_content = content.map(|json| Raw::from_json_string(json).unwrap());
        request
    };
    let kiln = host
        .client()
        .create_room(create("Kiln", None))
        .await
        .unwrap()
        .room_id()
        .to_string();
    let claim = format!(r#"{{"predecessor":{{"room_id":"{kiln}"}}}}"#);
    let other = host
        .client()
        .create_room(create("Not the kiln", Some(claim)))
        .await
        .unwrap()
        .room_id()
        .to_string();
    for room in [&kiln, &other] {
        wait_for(&mut guest_rooms, "bart's invitation", |rooms| {
            find(rooms, room).map(|_| ())
        })
        .await;
        guest.join_room(room).await.unwrap();
    }
    let rooms = wait_for(&mut guest_rooms, "bart in both rooms", |rooms| {
        [&kiln, &other]
            .iter()
            .all(|room| find(rooms, room).is_some_and(|r| r.membership == Membership::Joined))
            .then(|| rooms.clone())
    })
    .await;
    assert_eq!(find(&rooms, &other).unwrap().replaces, None);
    assert_eq!(find(&rooms, &kiln).unwrap().replaced_by, None);
}

/// How many rooms `a_new_room_is_encrypted_from_its_first_message` creates. A server may
/// show a room over sync before its encryption is switched on; how often it does depends
/// on the server and on how busy it is.
const NEW_ROOMS: usize = 6;

/// A message written the moment a room exists is encrypted. The room is handed out by
/// `create_room` only once this device knows that it is encrypted.
#[tokio::test(flavor = "multi_thread")]
async fn a_new_room_is_encrypted_from_its_first_message() {
    let Some(lab) = lab_url() else { return };
    let dir = tempfile::tempdir().unwrap();
    let store = StoreConfig {
        base: dir.path().to_str().unwrap().to_owned(),
        key: None,
    };
    let run = common::run();
    let (ruth_name, theo_name) = (format!("ruth{run}"), format!("theo{run}"));
    register(&lab, &ruth_name, "ruth-secret-1").await;
    let theo_id = register(&lab, &theo_name, "theo-secret-1").await;
    let (ruth, _ruth_sub, _ruth_rooms) = syncing(&store, &lab, &ruth_name, "ruth-secret-1").await;

    let mut rooms = Vec::new();
    for number in 0..NEW_ROOMS {
        // The last one is a direct chat, which the SDK creates in its own way.
        let room = if number + 1 < NEW_ROOMS {
            ruth.create_room(Some(&format!("Fresh {number}")), &[], true, None)
                .await
                .unwrap()
        } else {
            ruth.start_direct_chat(theo_id.as_str()).await.unwrap()
        };
        let (on_items, mut items) = channel::<Vec<TimelineItem>>();
        let timeline = ruth.open_timeline(&room, on_items).await.unwrap();
        timeline.send_text("for these eyes only").await.unwrap();
        wait_for(&mut items, "the first message sent", |items| {
            is_sent(items, "for these eyes only")
        })
        .await;
        rooms.push(room);
    }

    // What the server holds, which is what anyone running it can read. (Synapse may leave a
    // message just sent out of `/messages` for a moment: asked again until it is there, and
    // never in plain text.)
    let http = reqwest::Client::new();
    for room in &rooms {
        let mut types = Vec::new();
        for _ in 0..50 {
            let history: serde_json::Value = http
                .get(format!(
                    "{lab}/_matrix/client/v3/rooms/{room}/messages?dir=b&limit=50"
                ))
                .bearer_auth(token(&ruth))
                .send()
                .await
                .expect("lab server reachable")
                .json()
                .await
                .expect("a JSON response");
            types = history["chunk"]
                .as_array()
                .expect("events")
                .iter()
                .filter_map(|event| event["type"].as_str().map(str::to_owned))
                .collect();
            assert!(
                !types.iter().any(|t| t == "m.room.message"),
                "a message went out in plain text: {types:?}"
            );
            if types.iter().any(|t| t == "m.room.encrypted") {
                break;
            }
            tokio::time::sleep(Duration::from_millis(300)).await;
        }
        assert!(types.iter().any(|t| t == "m.room.encrypted"), "{types:?}");
    }
}

/// Puts account data on the account, or in a room, over the raw API.
async fn api_account_data(lab: &str, token: &str, user: &str, room: Option<&str>, kind: &str) {
    let path = match room {
        Some(room) => format!("user/{user}/rooms/{room}/account_data/{kind}"),
        None => format!("user/{user}/account_data/{kind}"),
    };
    let response = reqwest::Client::new()
        .put(format!("{lab}/_matrix/client/v3/{path}"))
        .bearer_auth(token)
        .json(&serde_json::json!({ "set": kind }))
        .send()
        .await
        .expect("lab server reachable");
    assert!(
        response.status().is_success(),
        "{kind}: {}",
        response.status()
    );
}

/// Developer mode: a message's source as the server sent it and, encrypted, as decrypted;
/// a room's version, creator and state (asked of the server); the account data that sync
/// brought, the account's and the room's, including what was there before the sign-in, and
/// the secret storage's with its secrets still encrypted.
#[allow(clippy::too_many_lines)] // one story, told in order
#[tokio::test(flavor = "multi_thread")]
async fn developer_mode_shows_what_events_and_rooms_are_made_of() {
    let Some(lab) = lab_url() else { return };
    let dir = tempfile::tempdir().unwrap();
    let store = StoreConfig {
        base: dir.path().to_str().unwrap().to_owned(),
        key: None,
    };
    let run = common::run();
    // (Names no other test of this program takes: a second "vera" or "wim" of the same run is refused.)
    let (vera_name, wim_name) = (format!("vesna{run}"), format!("wolf{run}"));
    let vera_id = register(&lab, &vera_name, "vera-secret-1").await;
    let wim_id = register(&lab, &wim_name, "wim-secret-1").await;
    // Account data that is on the account before this device signs in: its first sync
    // brings it.
    let elsewhere = api_login(&lab, &vera_name, "vera-secret-1").await;
    api_account_data(
        &lab,
        &elsewhere,
        vera_id.as_str(),
        None,
        "net.oele.test.before",
    )
    .await;
    let (vera, _vera_sub, mut vera_rooms) =
        syncing(&store, &lab, &vera_name, "vera-secret-1").await;
    let (wim, _wim_sub, mut wim_rooms) = syncing(&store, &lab, &wim_name, "wim-secret-1").await;

    let room = vera
        .create_room(Some("Sources"), &[wim_id.to_string()], true, None)
        .await
        .unwrap();
    wait_for(&mut wim_rooms, "wim's invitation", |rooms| {
        find(rooms, &room)
            .filter(|r| r.membership == Membership::Invited)
            .map(|_| ())
    })
    .await;
    wim.join_room(&room).await.unwrap();
    wait_for(&mut vera_rooms, "wim in the room", |rooms| {
        find(rooms, &room)
            .filter(|r| r.member_count == 2)
            .map(|_| ())
    })
    .await;
    wait_until_reachable(&lab, &vera).await;
    let (on_items, mut vera_items) = channel::<Vec<TimelineItem>>();
    let vera_timeline = vera.open_timeline(&room, on_items).await.unwrap();
    let (on_items, _wim_items) = channel::<Vec<TimelineItem>>();
    let wim_timeline = wim.open_timeline(&room, on_items).await.unwrap();

    // An encrypted message: as the server sent it, encrypted, and as decrypted here.
    let words = "what the server cannot read";
    wim_timeline.send_text(words).await.unwrap();
    let at_vera = wait_for(&mut vera_items, "wim's message at vera", |items| {
        sent_message(items, words)
    })
    .await;
    let source = vera_timeline.event_source(&at_vera).await.unwrap();
    assert_eq!(source.sender, wim_id.as_str());
    assert_eq!(source.room_id, room);
    assert!(source.event_id.starts_with('$'), "{source:?}");
    let original: serde_json::Value = serde_json::from_str(&source.original).unwrap();
    assert_eq!(original["type"], "m.room.encrypted", "{}", source.original);
    assert_eq!(original["event_id"], source.event_id.as_str());
    assert_eq!(original["content"]["algorithm"], "m.megolm.v1.aes-sha2");
    assert!(original["content"]["ciphertext"].is_string());
    assert!(!source.original.contains(words), "{}", source.original);
    let decrypted = source.decrypted.as_deref().expect("the decrypted form");
    let decrypted_json: serde_json::Value = serde_json::from_str(decrypted).unwrap();
    assert_eq!(decrypted_json["type"], "m.room.message", "{decrypted}");
    assert_eq!(decrypted_json["content"]["body"], words);
    assert_eq!(decrypted_json["event_id"], source.event_id.as_str());
    // Laid out to be read, two spaces to a level.
    assert!(
        source.original.starts_with("{\n  \""),
        "{}",
        source.original
    );

    // One that is not encrypted has no decrypted form.
    let open = vera
        .create_room(Some("Open sources"), &[], false, None)
        .await
        .unwrap();
    let (on_items, mut open_items) = channel::<Vec<TimelineItem>>();
    let open_timeline = vera.open_timeline(&open, on_items).await.unwrap();
    open_timeline.send_text("for anyone to read").await.unwrap();
    let in_open = wait_for(&mut open_items, "the open message sent", |items| {
        sent_message(items, "for anyone to read")
    })
    .await;
    let open_source = open_timeline.event_source(&in_open).await.unwrap();
    let open_json: serde_json::Value = serde_json::from_str(&open_source.original).unwrap();
    assert_eq!(
        open_json["type"], "m.room.message",
        "{}",
        open_source.original
    );
    assert_eq!(open_json["content"]["body"], "for anyone to read");
    assert_eq!(open_source.decrypted, None);

    // The room: its version, its creator and its state, by kind and then state key.
    let sources = vera.room_sources(&room).await.unwrap();
    assert_eq!(sources.room_id, room);
    assert_ne!(sources.version, "");
    assert_eq!(sources.creator.as_deref(), Some(vera_id.as_str()));
    let held: Vec<(&str, &str)> = sources
        .state
        .iter()
        .map(|s| (s.event_type.as_str(), s.state_key.as_str()))
        .collect();
    for wanted in [
        ("m.room.create", ""),
        ("m.room.member", vera_id.as_str()),
        ("m.room.member", wim_id.as_str()),
        ("m.room.encryption", ""),
        ("m.room.name", ""),
    ] {
        assert!(held.contains(&wanted), "{wanted:?} not in {held:?}");
    }
    let mut sorted = held.clone();
    sorted.sort_unstable();
    assert_eq!(held, sorted, "the state in order");
    let encryption = sources
        .state
        .iter()
        .find(|s| s.event_type == "m.room.encryption")
        .unwrap();
    let encryption: serde_json::Value = serde_json::from_str(&encryption.json).unwrap();
    assert_eq!(encryption["content"]["algorithm"], "m.megolm.v1.aes-sha2");
    assert_eq!(encryption["state_key"], "");

    // Account data set now, the account's and the room's, comes with the next sync. And
    // with a recovery key the account holds its secrets: shown, but only encrypted.
    let (_security_sub, mut vera_security) = security(&vera);
    wait_for(&mut vera_security, "vera's device verified", |s| {
        s.as_ref()
            .filter(|s| s.device == DeviceTrust::Verified)
            .map(|_| ())
    })
    .await;
    let key = vera.new_recovery_key().await.unwrap();
    api_account_data(
        &lab,
        &token(&vera),
        vera_id.as_str(),
        None,
        "net.oele.test.after",
    )
    .await;
    api_account_data(
        &lab,
        &token(&vera),
        vera_id.as_str(),
        Some(&room),
        "net.oele.test.room",
    )
    .await;
    let secrets = [
        "m.cross_signing.master",
        "m.cross_signing.self_signing",
        "m.cross_signing.user_signing",
        "m.megolm_backup.v1",
    ];
    let started = std::time::Instant::now();
    let sources = loop {
        let sources = vera.room_sources(&room).await.unwrap();
        let kinds: Vec<&str> = sources
            .account_data
            .iter()
            .map(|a| a.event_type.as_str())
            .collect();
        let in_room: Vec<&str> = sources
            .room_account_data
            .iter()
            .map(|a| a.event_type.as_str())
            .collect();
        if [
            "net.oele.test.before",
            "net.oele.test.after",
            "m.push_rules",
        ]
        .iter()
        .chain(&secrets)
        .chain(&["m.secret_storage.default_key"])
        .all(|wanted| kinds.contains(wanted))
            && kinds.iter().any(|k| k.starts_with("m.secret_storage.key."))
            && in_room.contains(&"net.oele.test.room")
        {
            break sources;
        }
        assert!(
            started.elapsed() < TIMEOUT,
            "the account data: {kinds:?}; the room's: {in_room:?}"
        );
        tokio::time::sleep(Duration::from_millis(200)).await;
    };
    let before = sources
        .account_data
        .iter()
        .find(|a| a.event_type == "net.oele.test.before")
        .unwrap();
    let before: serde_json::Value = serde_json::from_str(&before.json).unwrap();
    assert_eq!(before["type"], "net.oele.test.before");
    assert_eq!(before["content"]["set"], "net.oele.test.before");
    let mut kinds: Vec<&str> = sources
        .account_data
        .iter()
        .map(|a| a.event_type.as_str())
        .collect();
    let listed = kinds.clone();
    kinds.sort_unstable();
    assert_eq!(listed, kinds, "the account data in order");
    // No secret in the clear: each one is ciphertext with what decrypts it, and nothing of
    // the recovery key is anywhere.
    let compact: String = key.chars().filter(|c| !c.is_whitespace()).collect();
    for data in &sources.account_data {
        assert!(
            !data.json.contains(&key) && !data.json.contains(&compact),
            "{}",
            data.event_type
        );
        if !secrets.contains(&data.event_type.as_str()) {
            continue;
        }
        let json: serde_json::Value = serde_json::from_str(&data.json).unwrap();
        let encrypted = json["content"]["encrypted"]
            .as_object()
            .unwrap_or_else(|| panic!("{}: {}", data.event_type, data.json));
        assert!(!encrypted.is_empty());
        for secret in encrypted.values() {
            let mut parts: Vec<&str> = secret
                .as_object()
                .unwrap()
                .keys()
                .map(String::as_str)
                .collect();
            parts.sort_unstable();
            assert_eq!(parts, ["ciphertext", "iv", "mac"], "{}", data.json);
        }
        assert_eq!(
            json["content"].as_object().unwrap().len(),
            1,
            "{}",
            data.json
        );
    }
}

/// One member of a room as its details list them.
fn listed<'a>(details: &'a RoomDetails, user: &UserId) -> Option<&'a Member> {
    details.members.iter().find(|m| m.user_id == user.as_str())
}

/// The same, of details that may not have arrived yet.
fn member<'a>(details: Option<&'a RoomDetails>, user: &UserId) -> Option<&'a Member> {
    listed(details?, user)
}

/// A room looked at closely: who is in it and as what, naming it, saying what it is about,
/// and taking people out, each as far as one's role allows.
#[tokio::test(flavor = "multi_thread")]
#[allow(clippy::too_many_lines)] // one story, told in order
async fn room_details() {
    let Some(lab) = lab_url() else { return };
    let dir = tempfile::tempdir().unwrap();
    let store = StoreConfig {
        base: dir.path().to_str().unwrap().to_owned(),
        key: None,
    };
    let run = common::run();
    let (hana_name, igor_name, june_name) = (
        format!("hana{run}"),
        format!("igor{run}"),
        format!("june{run}"),
    );
    let hana_id = register(&lab, &hana_name, "hana-secret-1").await;
    let igor_id = register(&lab, &igor_name, "igor-secret-1").await;
    let june_id = register(&lab, &june_name, "june-secret-1").await;
    let (hana, _hana_sub, mut hana_rooms) =
        syncing(&store, &lab, &hana_name, "hana-secret-1").await;
    let (igor, _igor_sub, mut igor_rooms) =
        syncing(&store, &lab, &igor_name, "igor-secret-1").await;
    let (june, _june_sub, mut june_rooms) =
        syncing(&store, &lab, &june_name, "june-secret-1").await;
    igor.set_display_name("Igor Glazier").await.unwrap();

    let room = hana
        .create_room(Some("Studio"), &[igor_id.to_string()], true, None)
        .await
        .unwrap();
    // A room is looked at from inside: the timeline is open, as it is in an interface.
    let (on_items, _hana_items) = channel::<Vec<TimelineItem>>();
    let _hana_timeline = hana.open_timeline(&room, on_items).await.unwrap();
    let (on_details, mut hana_details) = channel::<Option<RoomDetails>>();
    let _hana_details_sub = hana
        .subscribe_room_details(&room, Box::new(move |d| on_details(Some(d))))
        .unwrap();

    // The one who made the room may do everything; the other is invited so far.
    let details = wait_for(&mut hana_details, "hana's view of the new room", |d| {
        let igor = member(d.as_ref(), &igor_id)?;
        let d = d.as_ref()?;
        // The name is set a step after the room is made, and reaches sync that much later;
        // the power levels come with the state the open timeline asks for, in their own time.
        (igor.membership == Membership::Invited
            && d.members_complete
            && d.name.is_some()
            && d.can_rename)
            .then(|| d.clone())
    })
    .await;
    assert_eq!(details.name.as_deref(), Some("Studio"));
    assert_eq!(details.topic, None);
    assert_eq!(details.address, None, "no address yet");
    assert!(details.can_rename && details.can_change_topic && details.can_invite);
    assert!(details.can_set_picture);
    let own = listed(&details, &hana_id).expect("hana is listed");
    assert!(own.is_own && !own.removable, "{own:?}");
    assert!(matches!(own.role, Role::Creator | Role::Admin), "{own:?}");
    assert_eq!(details.members[0].user_id, hana_id.as_str(), "joined first");
    let invited = listed(&details, &igor_id).unwrap();
    assert!(invited.removable && !invited.is_own, "{invited:?}");
    assert_eq!(invited.role, Role::Member);

    wait_for(&mut igor_rooms, "igor's invitation", |rooms| {
        find(rooms, &room)
            .filter(|r| r.membership == Membership::Invited)
            .map(|_| ())
    })
    .await;
    igor.join_room(&room).await.unwrap();
    wait_for(&mut hana_details, "igor joined, with his name", |d| {
        let igor = member(d.as_ref(), &igor_id)?;
        (igor.membership == Membership::Joined
            && igor.display_name.as_deref() == Some("Igor Glazier"))
        .then_some(())
    })
    .await;

    // Igor sees the same room, and that it is not his to change.
    wait_for(
        &mut igor_rooms,
        "igor's client to know he joined",
        |rooms| {
            find(rooms, &room)
                .filter(|r| r.membership == Membership::Joined)
                .map(|_| ())
        },
    )
    .await;
    let (on_items, _igor_items) = channel::<Vec<TimelineItem>>();
    let _igor_timeline = igor.open_timeline(&room, on_items).await.unwrap();
    let (on_details, mut igor_details) = channel::<Option<RoomDetails>>();
    let _igor_details_sub = igor
        .subscribe_room_details(&room, Box::new(move |d| on_details(Some(d))))
        .unwrap();
    let details = wait_for(&mut igor_details, "igor's view of the room", |d| {
        (member(d.as_ref(), &hana_id).is_some() && d.as_ref()?.members_complete)
            .then(|| d.clone().unwrap())
    })
    .await;
    assert!(
        !details.can_rename && !details.can_change_topic,
        "{details:?}"
    );
    let host = listed(&details, &hana_id).unwrap();
    assert!(!host.removable, "{host:?}");
    assert!(matches!(host.role, Role::Creator | Role::Admin), "{host:?}");
    assert!(igor.set_room_name(&room, "Mine now").await.is_err());

    // A new name and a topic reach everyone, in the details and in the room list.
    hana.set_room_name(&room, "Workshop").await.unwrap();
    hana.set_room_topic(&room, "Glass and grout").await.unwrap();
    for (details, whose) in [(&mut hana_details, "hana"), (&mut igor_details, "igor")] {
        wait_for(
            details,
            &format!("the new name and topic at {whose}"),
            |d| {
                let d = d.as_ref()?;
                (d.name.as_deref() == Some("Workshop")
                    && d.topic.as_deref() == Some("Glass and grout"))
                .then_some(())
            },
        )
        .await;
    }
    wait_for(
        &mut igor_rooms,
        "the new name and topic in igor's list",
        |rooms| {
            find(rooms, &room)
                .filter(|r| r.name == "Workshop" && r.topic.as_deref() == Some("Glass and grout"))
                .map(|_| ())
        },
    )
    .await;

    // An address, which the details carry for everyone: an interface shows it under the
    // room's name, as Element X does.
    let address = format!("#workshop-{run}:{}", hana_id.server_name());
    hana.set_address(&room, Some(&address)).await.unwrap();
    for (details, whose) in [(&mut hana_details, "hana"), (&mut igor_details, "igor")] {
        wait_for(details, &format!("the address at {whose}"), |d| {
            (d.as_ref()?.address.as_deref() == Some(address.as_str())).then_some(())
        })
        .await;
    }

    // A picture for the room reaches everyone too, in the details and in the room list.
    hana.set_room_picture(&room, "image/png", PICTURE.to_vec())
        .await
        .unwrap();
    let picture = wait_for(&mut igor_details, "the room's picture at igor", |d| {
        d.as_ref()?.avatar_url.clone()
    })
    .await;
    assert_ne!(igor.avatar(&picture, 96).await.unwrap(), [] as [u8; 0]);
    wait_for(
        &mut igor_rooms,
        "the room's picture in igor's list",
        |rooms| {
            find(rooms, &room)
                .filter(|r| r.avatar_url.is_some())
                .map(|_| ())
        },
    )
    .await;

    // An invitation can be taken back: June is listed as invited, then not at all, and
    // the invitation leaves her list.
    hana.invite(&room, june_id.as_str()).await.unwrap();
    wait_for(&mut hana_details, "june invited", |d| {
        member(d.as_ref(), &june_id)
            .filter(|m| m.membership == Membership::Invited)
            .map(|_| ())
    })
    .await;
    wait_for(&mut june_rooms, "june's invitation", |rooms| {
        find(rooms, &room).map(|_| ())
    })
    .await;
    hana.remove_member(&room, june_id.as_str()).await.unwrap();
    wait_for(&mut hana_details, "june no longer listed", |d| {
        (d.is_some() && member(d.as_ref(), &june_id).is_none()).then_some(())
    })
    .await;
    wait_for(
        &mut june_rooms,
        "the invitation gone from june's list",
        |rooms| find(rooms, &room).is_none().then_some(()),
    )
    .await;

    // Someone who joined can be taken out as well; the room leaves his list.
    hana.remove_member(&room, igor_id.as_str()).await.unwrap();
    wait_for(&mut hana_details, "igor no longer listed", |d| {
        (d.is_some() && member(d.as_ref(), &igor_id).is_none()).then_some(())
    })
    .await;
    wait_for(&mut igor_rooms, "the room gone from igor's list", |rooms| {
        find(rooms, &room).is_none().then_some(())
    })
    .await;
    wait_for(&mut hana_rooms, "hana alone in the room", |rooms| {
        find(rooms, &room)
            .filter(|r| r.member_count == 1)
            .map(|_| ())
    })
    .await;

    // Someone who is no longer in the room is still known to it, and can be banned from
    // it; a ban can be lifted, which does not bring them back.
    let standing = hana.standing(&room, igor_id.as_str()).await.unwrap();
    assert_eq!(standing.membership, Some(Membership::Left));
    assert!(standing.can_ban && !standing.can_unban, "{standing:?}");
    let own = hana.standing(&room, hana.user_id()).await.unwrap();
    assert!(!own.can_ban && !own.can_unban, "{own:?}");
    hana.ban_member(&room, igor_id.as_str(), Some(" left the kiln on "))
        .await
        .unwrap();
    wait_for_standing(&hana, &room, &igor_id, "igor banned", |s| {
        s.membership == Some(Membership::Banned)
            && s.can_unban
            && !s.can_ban
            && s.reason.as_deref() == Some("left the kiln on")
    })
    .await;
    // The room's details list him among the banned, with the reason, until the ban is lifted.
    wait_for(&mut hana_details, "igor listed as banned", |d| {
        d.as_ref()?
            .banned
            .iter()
            .find(|b| b.user_id == igor_id.as_str())
            .filter(|b| b.can_unban && b.reason.as_deref() == Some("left the kiln on"))
            .map(|_| ())
    })
    .await;
    hana.unban_member(&room, igor_id.as_str()).await.unwrap();
    wait_for(&mut hana_details, "nobody listed as banned", |d| {
        d.as_ref()?.banned.is_empty().then_some(())
    })
    .await;
    wait_for_standing(&hana, &room, &igor_id, "igor no longer banned", |s| {
        s.membership == Some(Membership::Left) && s.can_ban && !s.can_unban
    })
    .await;
    drop(june);
}

/// A change to someone's membership says who made it, and why where they said so, as the
/// conversation names who sent a message: a moderator removes someone with a reason, bans
/// them with another, lifts the ban and invites them again, and a third in the room sees
/// each as made by the moderator. What someone does themselves (taking up an invitation)
/// is theirs.
#[tokio::test(flavor = "multi_thread")]
#[allow(clippy::too_many_lines)] // one story, told in order
async fn a_change_of_membership_says_who_made_it_and_why() {
    let Some(lab) = lab_url() else { return };
    let dir = tempfile::tempdir().unwrap();
    let store = StoreConfig {
        base: dir.path().to_str().unwrap().to_owned(),
        key: None,
    };
    let run = common::run();
    let (mona_name, nils_name, otto_name) = (
        format!("modmona{run}"),
        format!("modnils{run}"),
        format!("modotto{run}"),
    );
    let mona_id = register(&lab, &mona_name, "mona-secret-1").await;
    let nils_id = register(&lab, &nils_name, "nils-secret-1").await;
    let otto_id = register(&lab, &otto_name, "otto-secret-1").await;
    let (mona, _mona_sub, _mona_rooms) = syncing(&store, &lab, &mona_name, "mona-secret-1").await;
    let (nils, _nils_sub, mut nils_rooms) =
        syncing(&store, &lab, &nils_name, "nils-secret-1").await;
    let (otto, _otto_sub, mut otto_rooms) =
        syncing(&store, &lab, &otto_name, "otto-secret-1").await;
    mona.set_display_name("Mona Kiln").await.unwrap();

    let room = mona
        .create_room(
            Some("Glaze room"),
            &[nils_id.to_string(), otto_id.to_string()],
            false,
            None,
        )
        .await
        .unwrap();
    for (app, rooms, whose) in [
        (&nils, &mut nils_rooms, "nils"),
        (&otto, &mut otto_rooms, "otto"),
    ] {
        wait_for(rooms, &format!("{whose}'s invitation"), |rooms| {
            find(rooms, &room)
                .filter(|r| r.membership == Membership::Invited)
                .map(|_| ())
        })
        .await;
        app.join_room(&room).await.unwrap();
    }
    let (on_items, mut otto_items) = channel::<Vec<TimelineItem>>();
    let _otto_timeline = otto.open_timeline(&room, on_items).await.unwrap();
    wait_for(&mut otto_items, "nils joined, at otto", |items| {
        items
            .iter()
            .any(|item| matches!(item, TimelineItem::Event { body: EventBody::Membership { user_id, change, .. }, .. }
                if user_id == nils_id.as_str() && change.as_deref() == Some("invitation_accepted")))
            .then_some(())
    })
    .await;

    // Removed with why (by a command, as the composer sends it), banned with why over two
    // lines, the ban lifted, and invited again: each by Mona.
    let done = mona
        .run_command(&room, &format!("/kick {nils_id} clay on the ceiling"))
        .await
        .unwrap();
    assert!(done.done, "{done:?}");
    mona.ban_member(&room, nils_id.as_str(), Some("left the\nkiln on"))
        .await
        .unwrap();
    mona.unban_member(&room, nils_id.as_str()).await.unwrap();
    mona.invite(&room, nils_id.as_str()).await.unwrap();

    // Otto sees each with Mona as the one who made it, by her name as his conversation
    // names her (also on what she sends), and why: as one line. Nils joined by himself.
    let changes = wait_for(&mut otto_items, "the four changes, at otto", |items| {
        let mut about_nils: Vec<_> = items
            .iter()
            .filter_map(|item| match item {
                TimelineItem::Event {
                    body:
                        EventBody::Membership {
                            user_id,
                            change: Some(change),
                            actor,
                            actor_name,
                            reason,
                            ..
                        },
                    sender,
                    sender_name,
                    ..
                } if user_id == nils_id.as_str() => Some((
                    change.clone(),
                    actor.clone(),
                    actor_name.clone(),
                    reason.clone(),
                    sender.clone(),
                    sender_name.clone(),
                )),
                _ => None,
            })
            .collect();
        // From his joining on (the conversation need not reach back to his invitation).
        let joined = about_nils
            .iter()
            .position(|(change, ..)| change == "invitation_accepted")?;
        about_nils.drain(..joined);
        (about_nils.len() == 5).then_some(about_nils)
    })
    .await;
    let expected = [
        ("invitation_accepted", nils_id.as_str(), None),
        ("kicked", mona_id.as_str(), Some("clay on the ceiling")),
        ("banned", mona_id.as_str(), Some("left the kiln on")),
        ("unbanned", mona_id.as_str(), None),
        ("invited", mona_id.as_str(), None),
    ];
    for ((change, actor, actor_name, reason, sender, sender_name), (want, by, why)) in
        changes.iter().zip(expected)
    {
        assert_eq!(change, want, "{changes:#?}");
        assert_eq!(actor, by, "who made {change}: {changes:#?}");
        assert_eq!(actor, sender, "the actor is the sender: {changes:#?}");
        assert_eq!(
            actor_name, sender_name,
            "named as the sender is: {changes:#?}"
        );
        if by == mona_id.as_str() {
            assert_eq!(actor_name.as_deref(), Some("Mona Kiln"), "{changes:#?}");
        }
        assert_eq!(reason.as_deref(), why, "why {change}: {changes:#?}");
    }
}

/// Waits until someone stands to a room as asked: what happens to them reaches this
/// device with the next sync.
async fn wait_for_standing(
    app: &App,
    room: &str,
    user: &UserId,
    what: &str,
    holds: impl Fn(&Standing) -> bool,
) {
    let mut last = None;
    for _ in 0..150 {
        let standing = app.standing(room, user.as_str()).await.unwrap();
        if holds(&standing) {
            return;
        }
        last = Some(standing);
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    panic!("timed out waiting for {what}: {last:?}");
}

/// One device of the account as a list of them has it.
fn listed_device<'a>(devices: &'a [Device], app: &App) -> Option<&'a Device> {
    devices.iter().find(|d| d.id == app.device_id())
}

/// The account's devices: the list, a verified device vouching for a new sign-in, and
/// signing a device out from another one.
#[tokio::test(flavor = "multi_thread")]
#[allow(clippy::too_many_lines)] // one story, told in order
async fn devices() {
    let Some(lab) = lab_url() else { return };
    let dir = tempfile::tempdir().unwrap();
    let store = StoreConfig {
        base: dir.path().to_str().unwrap().to_owned(),
        key: None,
    };
    let name = format!("kira{}", common::run());
    register(&lab, &name, "kira-secret-1").await;
    let (laptop, _laptop_sub, _laptop_rooms) = syncing(&store, &lab, &name, "kira-secret-1").await;
    let (_laptop_security_sub, mut laptop_security) = security(&laptop);
    wait_for(&mut laptop_security, "the first device trusted", is_trusted).await;
    let (on_devices, mut laptop_devices) = channel::<Vec<Device>>();
    let _laptop_devices_sub = laptop.subscribe_devices(on_devices);

    // Alone at first: this device, vouched for, under the name it signed in with.
    let own = wait_for(&mut laptop_devices, "the laptop in its own list", |d| {
        listed_device(d, &laptop)
            .filter(|own| own.trust == DeviceTrust::Verified)
            .cloned()
    })
    .await;
    assert!(own.is_current, "{own:?}");
    assert_eq!(own.name.as_deref(), Some("core test"));
    assert_eq!(laptop_devices.borrow().len(), 1);

    // A second sign-in shows up, and nothing vouches for it yet.
    let (phone, _phone_sub, _phone_rooms) = syncing(&store, &lab, &name, "kira-secret-1").await;
    wait_until_reachable(&lab, &phone).await;
    wait_for(
        &mut laptop_devices,
        "the phone in the list, not verified",
        |d| {
            listed_device(d, &phone)
                .filter(|phone| phone.trust == DeviceTrust::Unverified && !phone.is_current)
                .map(|_| ())
        },
    )
    .await;
    assert_eq!(
        laptop_devices.borrow()[0].id,
        laptop.device_id(),
        "this device comes first"
    );

    // The laptop offers to compare emoji with it. From there it is the usual comparison.
    let (_laptop_stage_sub, mut laptop_stage) = verification(&laptop);
    let (_phone_stage_sub, mut phone_stage) = verification(&phone);
    laptop
        .request_verification_of(phone.device_id())
        .await
        .unwrap();
    wait_for(&mut phone_stage, "the laptop's offer on the phone", |stage| {
        matches!(stage, Verification::Requested { device_id, .. } if device_id == laptop.device_id())
            .then_some(())
    })
    .await;
    phone.accept_verification().await.unwrap();
    let on_phone = wait_for(&mut phone_stage, "emoji on the phone", emoji_shown).await;
    let on_laptop = wait_for(&mut laptop_stage, "emoji on the laptop", emoji_shown).await;
    assert_eq!(on_phone, on_laptop);
    laptop.confirm_verification().await.unwrap();
    phone.confirm_verification().await.unwrap();
    for (stage, what) in [
        (&mut phone_stage, "done on the phone"),
        (&mut laptop_stage, "done on the laptop"),
    ] {
        wait_for(stage, what, |stage| {
            (*stage == Verification::Done).then_some(())
        })
        .await;
    }
    wait_for(&mut laptop_devices, "the phone verified in the list", |d| {
        listed_device(d, &phone)
            .filter(|phone| phone.trust == DeviceTrust::Verified)
            .map(|_| ())
    })
    .await;
    let (_phone_security_sub, mut phone_security) = security(&phone);
    wait_for(&mut phone_security, "the phone trusted", is_trusted).await;

    // Signing the phone and a tablet out from the laptop, both at once, takes the account's
    // password. Each is told, and both are gone from the list.
    let (tablet, _tablet_sub, _tablet_rooms) = syncing(&store, &lab, &name, "kira-secret-1").await;
    wait_for(&mut laptop_devices, "the tablet in the list", |d| {
        listed_device(d, &tablet).map(|_| ())
    })
    .await;
    let (on_sync, mut phone_sync) = channel::<Option<SyncState>>();
    let _phone_sync_sub = phone.subscribe_sync_state(Box::new(move |s| on_sync(Some(s))));
    let (on_sync, mut tablet_sync) = channel::<Option<SyncState>>();
    let _tablet_sync_sub = tablet.subscribe_sync_state(Box::new(move |s| on_sync(Some(s))));
    let both = [phone.device_id().to_owned(), tablet.device_id().to_owned()];
    let refused = laptop.sign_out_devices(&both, "not the password").await;
    assert!(
        matches!(refused, Err(smaltino_core::Error::WrongPassword)),
        "{refused:?}"
    );
    laptop
        .sign_out_devices(&both, "kira-secret-1")
        .await
        .unwrap();
    wait_for(
        &mut laptop_devices,
        "the phone and the tablet gone from the list",
        |d| {
            (!d.is_empty()
                && listed_device(d, &phone).is_none()
                && listed_device(d, &tablet).is_none())
            .then_some(())
        },
    )
    .await;
    for (sync, what) in [
        (&mut phone_sync, "the phone told that it is signed out"),
        (&mut tablet_sync, "the tablet told that it is signed out"),
    ] {
        wait_for(sync, what, |state| {
            matches!(state, Some(SyncState::SignedOut)).then_some(())
        })
        .await;
    }
    assert!(listed_device(&laptop_devices.borrow(), &laptop).is_some());
}

/// The names of the rooms in a list, sorted, so that their order does not matter.
fn names(list: &RoomList) -> Vec<&str> {
    let mut names: Vec<&str> = list.rooms.iter().map(|r| r.name.as_str()).collect();
    names.sort_unstable();
    names
}

/// A room list that shows its first rooms, more when asked, and only those whose name
/// matches when asked for that.
#[tokio::test(flavor = "multi_thread")]
async fn finding_rooms_and_asking_for_more() {
    let Some(lab) = lab_url() else { return };
    let dir = tempfile::tempdir().unwrap();
    let store = StoreConfig {
        base: dir.path().to_str().unwrap().to_owned(),
        key: None,
    };
    let name = format!("lars{}", common::run());
    register(&lab, &name, "lars-secret-1").await;
    let lars = App::login(&store, &lab, &name, "lars-secret-1", "core test")
        .await
        .unwrap();
    // Two rooms at a time, where the interface gets two hundred.
    let (on_rooms, mut list) = channel::<RoomList>();
    let rooms = lars.subscribe_rooms_by(2, on_rooms);
    lars.start_sync().await;
    let mut created = Vec::new();
    for room in ["Kiln one", "Kiln two", "Glaze", "Grout", "Border"] {
        created.push(
            lars.create_room(Some(room), &[], false, None)
                .await
                .unwrap(),
        );
    }

    // The latest two, and word that there are more.
    wait_for(&mut list, "the first two rooms", |list| {
        (names(list) == ["Border", "Grout"] && list.has_more).then_some(())
    })
    .await;
    rooms.show_more();
    wait_for(&mut list, "four rooms", |list| {
        (list.rooms.len() == 4 && list.has_more).then_some(())
    })
    .await;
    rooms.show_more();
    wait_for(&mut list, "all five rooms, and no more", |list| {
        (list.rooms.len() == 5 && !list.has_more).then_some(())
    })
    .await;

    // By name, whatever the case, among all rooms and not only those listed before.
    rooms.find("kiln");
    wait_for(&mut list, "the two kiln rooms", |list| {
        (names(list) == ["Kiln one", "Kiln two"]).then_some(())
    })
    .await;
    rooms.find("  KILN T ");
    wait_for(&mut list, "one kiln room", |list| {
        (names(list) == ["Kiln two"] && !list.has_more).then_some(())
    })
    .await;
    rooms.find("slate");
    wait_for(&mut list, "no room by that name", |list| {
        (list.rooms.is_empty() && !list.has_more).then_some(())
    })
    .await;
    // Without a text the list is what it was at first.
    rooms.find("");
    wait_for(&mut list, "the first two rooms again", |list| {
        (names(list) == ["Border", "Grout"] && list.has_more).then_some(())
    })
    .await;

    // A manually unread room outside the first page still matches. Its space and
    // favourite status can overlap the quick filter.
    lars.mark_room_unread(&created[0], true).await.unwrap();
    lars.set_favourite(&created[0], true).await.unwrap();
    rooms.set_filter(vec![RoomListFilter::Unread], Some(vec![created[0].clone()]));
    wait_for(&mut list, "the older unread room", |list| {
        (names(list) == ["Kiln one"] && list.rooms[0].marked_unread && !list.has_more).then_some(())
    })
    .await;
    rooms.set_filter(vec![RoomListFilter::Favourites], None);
    rooms.find("kiln");
    wait_for(&mut list, "the matching favourite", |list| {
        (names(list) == ["Kiln one"] && list.rooms[0].is_favourite && !list.has_more).then_some(())
    })
    .await;
    rooms.set_filter(vec![], Some(vec![]));
    wait_for(&mut list, "an empty space", |list| {
        (list.rooms.is_empty() && !list.has_more).then_some(())
    })
    .await;
    let (notify, mut scoped) = channel::<RoomList>();
    let _scope = lars.subscribe_filtered_rooms(
        vec![RoomListFilter::Rooms],
        Some(vec![created[1].clone(), created[2].clone()]),
        "kiln",
        notify,
    );
    wait_for(&mut scoped, "initially scoped room-name search", |list| {
        assert!(list.rooms.iter().all(|room| room.id == created[1]));
        (names(list) == ["Kiln two"] && !list.has_more).then_some(())
    })
    .await;

    combined_room_filters(&lars, &created).await;
}

async fn combined_room_filters(lars: &App, created: &[String]) {
    // Leave one favourite read and another unread room outside Favourites.
    // The intersection is older than the first page of the unfiltered list.
    lars.set_favourite(&created[1], true).await.unwrap();
    lars.mark_room_unread(&created[2], true).await.unwrap();
    let (notify, mut list) = channel::<RoomList>();
    let rooms = lars.subscribe_rooms_by(2, notify);
    rooms.show_more();
    rooms.show_more();
    wait_for(&mut list, "both distractors", |list| {
        (find(&list.rooms, &created[1]).is_some_and(|r| r.is_favourite)
            && find(&list.rooms, &created[2]).is_some_and(|r| r.marked_unread))
        .then_some(())
    })
    .await;
    rooms.set_filter(
        vec![
            RoomListFilter::Unread,
            RoomListFilter::Favourites,
            RoomListFilter::Rooms,
        ],
        None,
    );
    wait_for(&mut list, "only the unread favourite", |list| {
        (names(list) == ["Kiln one"] && !list.has_more).then_some(())
    })
    .await;
    rooms.set_filter(vec![RoomListFilter::Unread, RoomListFilter::Mentions], None);
    wait_for(&mut list, "manual unread is not a mention", |list| {
        (list.rooms.is_empty() && !list.has_more).then_some(())
    })
    .await;
    rooms.set_filter(vec![], None);
    wait_for(&mut list, "clearing returns to the first page", |list| {
        (list.rooms.len() == 2 && list.has_more).then_some(())
    })
    .await;
}

/// An interface opens a conversation the moment the room list says the user is in the
/// room, which is while `join_room` is still waiting for sync to say so too. What is
/// written after that must show in the timeline opened then.
#[tokio::test(flavor = "multi_thread")]
async fn a_conversation_opened_the_moment_it_is_joined_shows_what_follows() {
    let Some(lab) = lab_url() else { return };
    let dir = tempfile::tempdir().unwrap();
    let store = StoreConfig {
        base: dir.path().to_str().unwrap().to_owned(),
        key: None,
    };
    let run = common::run();
    let (ada_name, bram_name) = (format!("ada{run}"), format!("bram{run}"));
    let ada_id = register(&lab, &ada_name, "ada-secret-1").await;
    register(&lab, &bram_name, "bram-secret-1").await;
    let (bram, _bram_sub, _bram_rooms) = syncing(&store, &lab, &bram_name, "bram-secret-1").await;
    let (ada, _ada_sub, mut ada_rooms) = syncing(&store, &lab, &ada_name, "ada-secret-1").await;

    let room = bram
        .create_room(Some("Plans"), &[ada_id.to_string()], true, None)
        .await
        .unwrap();
    wait_for(&mut ada_rooms, "ada's invitation", |rooms| {
        find(rooms, &room).map(|_| ())
    })
    .await;

    let (on_items, mut ada_items) = channel::<Vec<TimelineItem>>();
    let (joined, ada_timeline) = tokio::join!(ada.join_room(&room), async {
        wait_for(&mut ada_rooms, "ada's list to say joined", |rooms| {
            find(rooms, &room)
                .filter(|r| r.membership == Membership::Joined)
                .map(|_| ())
        })
        .await;
        ada.open_timeline(&room, on_items).await.unwrap()
    });
    joined.unwrap();

    let (on_bram_items, _bram_items) = channel::<Vec<TimelineItem>>();
    let bram_timeline = bram.open_timeline(&room, on_bram_items).await.unwrap();
    bram_timeline.send_text("lunch at one?").await.unwrap();
    wait_for(&mut ada_items, "bram's message at ada", |items| {
        has_text(items, "lunch at one?")
    })
    .await;
    drop(ada_timeline);
}

/// A sign-in that cannot reach its server says why, not only that a request failed: what
/// lies behind an error is part of its message.
#[tokio::test(flavor = "multi_thread")]
async fn an_error_says_what_lies_behind_it() {
    let Some(_lab) = lab_url() else { return };
    let dir = tempfile::tempdir().unwrap();
    let store = StoreConfig {
        base: dir.path().to_str().unwrap().to_owned(),
        key: None,
    };
    // Nothing listens on port 1.
    let attempt = App::login(
        &store,
        "http://127.0.0.1:1",
        "nobody",
        "nothing",
        "core test",
    )
    .await;
    let Err(error) = attempt else {
        panic!("signed in without a server");
    };
    let message = error.message();
    assert!(message.to_lowercase().contains("refused"), "{message}");
}

/// Searching an unencrypted room is the homeserver's work, and reaches messages from
/// before the searcher was in the room, which their device has never loaded.
#[tokio::test(flavor = "multi_thread")]
async fn search_in_an_unencrypted_room_is_done_by_the_server() {
    let Some(lab) = lab_url() else { return };
    let dir = tempfile::tempdir().unwrap();
    let store = StoreConfig {
        base: dir.path().to_str().unwrap().to_owned(),
        key: None,
    };
    let run = common::run();
    let (cleo_name, dov_name) = (format!("cleo{run}"), format!("dov{run}"));
    register(&lab, &cleo_name, "cleo-secret-1").await;
    let dov_id = register(&lab, &dov_name, "dov-secret-1").await;
    let (cleo, _cleo_sub, _cleo_rooms) = syncing(&store, &lab, &cleo_name, "cleo-secret-1").await;

    // Cleo fills a room that is not encrypted: one message to find, then more than a
    // sync answer carries.
    let room = cleo
        .create_room(Some("Notices"), &[], false, None)
        .await
        .unwrap();
    let (on_items, mut cleo_items) = channel::<Vec<TimelineItem>>();
    let cleo_timeline = cleo.open_timeline(&room, on_items).await.unwrap();
    cleo_timeline
        .send_text("The kiln is free on Friday")
        .await
        .unwrap();
    for n in 1..=HISTORY {
        cleo_timeline
            .send_text(&format!("filler {n}"))
            .await
            .unwrap();
    }
    let last = format!("filler {HISTORY}");
    wait_while_sending(&mut cleo_items, "cleo's messages on the server", |items| {
        is_sent(items, &last)
    })
    .await;

    // Dov comes later and has none of that on his device.
    cleo.invite(&room, dov_id.as_str()).await.unwrap();
    let (dov, _dov_sub, mut dov_rooms) = syncing(&store, &lab, &dov_name, "dov-secret-1").await;
    wait_for(&mut dov_rooms, "dov's invitation", |rooms| {
        find(rooms, &room).map(|_| ())
    })
    .await;
    dov.join_room(&room).await.unwrap();

    let found = dov
        .search_room(&room, "kiln", &SearchFilter::default(), None)
        .await
        .unwrap();
    assert!(found.on_server, "{found:?}");
    let texts: Vec<&str> = found.hits.iter().map(|hit| hit.text.as_str()).collect();
    assert_eq!(texts, ["The kiln is free on Friday"]);
    assert_eq!(found.hits[0].sender.user_id, cleo.user_id());

    // Nothing says "grout".
    let none = dov
        .search_room(&room, "grout", &SearchFilter::default(), None)
        .await
        .unwrap();
    assert!(none.on_server && none.hits.is_empty(), "{none:?}");
}

/// An encrypted room is searched on the device, among the messages it holds: every word
/// asked for, in any order, in capitals or not, and a corrected message by what it says
/// now.
#[tokio::test(flavor = "multi_thread")]
async fn search_in_an_encrypted_room_is_done_on_the_device() {
    let Some(lab) = lab_url() else { return };
    let dir = tempfile::tempdir().unwrap();
    let store = StoreConfig {
        base: dir.path().to_str().unwrap().to_owned(),
        key: None,
    };
    let run = common::run();
    let (elsa_name, finn_name) = (format!("elsa{run}"), format!("fons{run}"));
    register(&lab, &elsa_name, "elsa-secret-1").await;
    let finn_id = register(&lab, &finn_name, "fons-secret-1").await;
    let (elsa, _elsa_sub, _elsa_rooms) = syncing(&store, &lab, &elsa_name, "elsa-secret-1").await;
    let (fons, _fons_sub, mut fons_rooms) =
        syncing(&store, &lab, &finn_name, "fons-secret-1").await;

    let room = elsa
        .create_room(Some("Studio"), &[finn_id.to_string()], true, None)
        .await
        .unwrap();
    wait_for(&mut fons_rooms, "fons's invitation", |rooms| {
        find(rooms, &room).map(|_| ())
    })
    .await;
    fons.join_room(&room).await.unwrap();
    let (on_items, mut elsa_items) = channel::<Vec<TimelineItem>>();
    let elsa_timeline = elsa.open_timeline(&room, on_items).await.unwrap();
    let (on_items, mut fons_items) = channel::<Vec<TimelineItem>>();
    let _fons_timeline = fons.open_timeline(&room, on_items).await.unwrap();

    elsa_timeline
        .send_text("The kiln is free on Friday")
        .await
        .unwrap();
    elsa_timeline.send_text("lunch at one?").await.unwrap();
    elsa_timeline
        .send_text("bring the blue sheets")
        .await
        .unwrap();
    let blue = wait_for(&mut elsa_items, "elsa's messages sent", |items| {
        sent_message(items, "bring the blue sheets")
    })
    .await;
    wait_for(&mut fons_items, "elsa's messages at fons", |items| {
        has_text(items, "bring the blue sheets")
    })
    .await;

    // Fons finds what he received, by words in any order and any case. Within a moment:
    // a message that arrived before its key is stored as unreadable first, and as what it
    // says once the key is there. Seen once in sixty runs on a busy machine.
    let started = std::time::Instant::now();
    let found = loop {
        let found = fons
            .search_room(&room, "FRIDAY kiln", &SearchFilter::default(), None)
            .await
            .unwrap();
        if !found.hits.is_empty() || started.elapsed() > TIMEOUT {
            break found;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    };
    assert!(!found.on_server, "{found:?}");
    let texts: Vec<&str> = found.hits.iter().map(|hit| hit.text.as_str()).collect();
    assert_eq!(texts, ["The kiln is free on Friday"]);
    assert_eq!(found.hits[0].sender.user_id, elsa.user_id());
    assert!(
        found.looked_through >= 3 && found.oldest.is_some(),
        "{found:?}"
    );
    let none = fons
        .search_room(&room, "grout", &SearchFilter::default(), None)
        .await
        .unwrap();
    assert_eq!(none.hits, []);

    // Elsa corrects a message. It is found by its new words and no longer by the old.
    elsa_timeline
        .edit(&blue, "bring the green sheets")
        .await
        .unwrap();
    wait_for(&mut fons_items, "the correction at fons", |items| {
        has_text(items, "bring the green sheets")
    })
    .await;
    let green = fons
        .search_room(&room, "green", &SearchFilter::default(), None)
        .await
        .unwrap();
    let texts: Vec<&str> = green.hits.iter().map(|hit| hit.text.as_str()).collect();
    assert_eq!(texts, ["bring the green sheets"]);
    let none = fons
        .search_room(&room, "blue", &SearchFilter::default(), None)
        .await
        .unwrap();
    assert_eq!(none.hits, []);
}

/// Where a message is shown in one line it is shown in its words, not in the Markdown that
/// many clients send as the plain text of a formatted one: in the quotation above an answer,
/// under a message with a thread, in the list of rooms, in what is announced, among the pinned
/// ones and in what a search finds. Its own text stays as it was sent, for copying. Here in a
/// room the server can read, and searches.
#[tokio::test(flavor = "multi_thread")]
async fn a_formatted_message_is_one_line_of_its_words() {
    Box::pin(one_line_of_its_words(false)).await;
}

/// The same in an encrypted room, which this device searches.
#[tokio::test(flavor = "multi_thread")]
async fn a_formatted_message_is_one_line_of_its_words_where_encrypted() {
    Box::pin(one_line_of_its_words(true)).await;
}

#[allow(clippy::too_many_lines)] // one story, told in order
async fn one_line_of_its_words(encrypted: bool) {
    let Some(lab) = lab_url() else { return };
    let dir = tempfile::tempdir().unwrap();
    let store = StoreConfig {
        base: dir.path().to_str().unwrap().to_owned(),
        key: None,
    };
    let names = if encrypted {
        ("sealedjet", "sealedkim")
    } else {
        ("openjet", "openkim")
    };
    let (writer, reader, _reader_sub, mut reader_rooms) = Box::pin(writer_and_reader(
        &lab,
        (&store, &store),
        names,
        "Glazes",
        encrypted,
    ))
    .await;
    let (on_news, mut news) = collecting::<Announcement>();
    let _news = reader.subscribe_announcements(on_news);
    let (on_items, mut items) = channel::<Vec<TimelineItem>>();
    let timeline = reader.open_timeline(&writer.room, on_items).await.unwrap();
    let room_id = matrix_sdk::ruma::RoomId::parse(&writer.room).unwrap();
    // As another client sends them: whatever it likes, past this one's own way of writing.
    let other_client = writer.app.client().get_room(&room_id).unwrap();
    let send = async |content: serde_json::Value| {
        other_client
            .send_raw("m.room.message", content)
            .await
            .unwrap();
    };

    let reader_id = reader.user_id().to_owned();
    let to_reader = format!("https://matrix.to/#/{reader_id}");
    let typed = format!("[@kim]({to_reader}): run `kiln --cone 6`, then the **blue** glaze");
    let words = "@kim: run kiln --cone 6, then the blue glaze";
    let formatted = |body: &str, html: &str| {
        serde_json::json!({
            "msgtype": "m.text", "body": body,
            "format": "org.matrix.custom.html", "formatted_body": html,
        })
    };
    send(formatted(
        &typed,
        &format!(
            "<a href=\"{to_reader}\">@kim</a>: run <code>kiln --cone 6</code>, then the <strong>blue</strong> glaze"
        ),
    ))
    .await;

    // The message itself has the text it was sent with, which is what copying it gives.
    let (at_reader, question) = wait_for(&mut items, "the message at the reader", |items| {
        Some((sent_message(items, &typed)?, event_id_of(items, &typed)?))
    })
    .await;
    wait_for(&mut reader_rooms, "its words in the list of rooms", |all| {
        (latest_text(all, &writer.room).as_deref() == Some(words)).then_some(())
    })
    .await;
    wait_for(&mut news, "its words announced", |all| {
        all.iter().any(|told| told.text == words).then_some(())
    })
    .await;
    let unread = reader.unread_messages(&writer.room, 10).await.unwrap();
    assert!(unread.iter().any(|told| told.text == words), "{unread:?}");

    // The quotation above an answer to it, at both.
    timeline.send_reply(&at_reader, "on it", &[]).await.unwrap();
    let mut writer_items = writer.items.clone();
    for (who, items) in [("reader", &mut items), ("writer", &mut writer_items)] {
        wait_for(
            items,
            &format!("the quotation in its words at the {who}"),
            |items| {
                items.iter().find_map(|item| match item {
                    TimelineItem::Event {
                        reply_to: Some(quoted),
                        ..
                    } if text_of(item) == Some("on it") => {
                        (quoted.text.as_deref() == Some(words)).then_some(())
                    }
                    _ => None,
                })
            },
        )
        .await;
    }

    // What a search finds: a phrase that is partly bold, shown and marked as it is said.
    let started = std::time::Instant::now();
    let found = loop {
        let found = reader
            .search_room(
                &writer.room,
                "\"blue glaze\"",
                &SearchFilter::default(),
                None,
            )
            .await
            .unwrap();
        if !found.hits.is_empty() || started.elapsed() > TIMEOUT {
            break found;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    };
    assert_eq!(found.on_server, !encrypted);
    let shown: Vec<&str> = found.hits.iter().map(|hit| hit.excerpt.as_str()).collect();
    assert_eq!(shown, [words]);
    assert_eq!(found.marks, ["blue glaze"]);
    if encrypted {
        // Where a link leads is found too, though it is not among the words, as the server
        // finds it.
        let led = reader
            .search_room(&writer.room, "matrix.to", &SearchFilter::default(), None)
            .await
            .unwrap();
        assert_eq!(led.hits.len(), 1, "{led:?}");
        assert_eq!(led.hits[0].excerpt, words);
    }

    // The latest answer in a thread, under the message it hangs under and in the room's
    // threads: a list as it is counted.
    let mut answer = formatted(
        "Two things:\n\n1. **cool** it\n2. open it",
        "<p>Two things:</p>\n<ol>\n<li><strong>cool</strong> it</li>\n<li>open it</li>\n</ol>\n",
    );
    answer["m.relates_to"] = serde_json::json!({ "rel_type": "m.thread", "event_id": question });
    send(answer).await;
    let in_thread = "Two things: 1. cool it 2. open it";
    wait_for(
        &mut items,
        "the answer in the thread, in its words",
        |items| {
            let (_, thread) = message_and_thread(items, &typed)?;
            (thread?.latest_text.as_deref() == Some(in_thread)).then_some(())
        },
    )
    .await;
    let threads = reader.room_threads(&writer.room).await.unwrap();
    assert_eq!(threads.len(), 1, "{threads:?}");
    assert_eq!(threads[0].text, words);
    if !encrypted {
        assert_eq!(threads[0].latest_text.as_deref(), Some(in_thread));
    }

    // Corrected: the pinned message says what it says now, and its versions are there each in
    // their words, with a line for each paragraph.
    let mut correction = formatted("* wait", "* wait");
    correction["m.new_content"] = formatted(
        "[@kim](https://matrix.to): *wait*\n\nthe kiln is hot",
        &format!("<p><a href=\"{to_reader}\">@kim</a>: <em>wait</em></p>\n<p>the kiln is hot</p>"),
    );
    correction["m.relates_to"] =
        serde_json::json!({ "rel_type": "m.replace", "event_id": question });
    send(correction).await;
    wait_for(&mut items, "the correction at the reader", |items| {
        has_text(
            items,
            "[@kim](https://matrix.to): *wait*\n\nthe kiln is hot",
        )
    })
    .await;
    writer
        .app
        .set_pinned(&writer.room, &question, true)
        .await
        .unwrap();
    let started = std::time::Instant::now();
    let pinned = loop {
        let pinned = reader.pins(&writer.room).await.unwrap().messages;
        if !pinned.is_empty() || started.elapsed() > TIMEOUT {
            break pinned;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    };
    let pinned: Vec<_> = pinned.iter().map(|pin| pin.text.as_deref()).collect();
    assert_eq!(pinned, [Some("@kim: wait the kiln is hot")]);
    let versions = timeline.edit_history(&at_reader).await.unwrap();
    assert_eq!(
        versions.iter().map(|v| v.text.as_str()).collect::<Vec<_>>(),
        [words, "@kim: wait\nthe kiln is hot"]
    );
}

/// Beside its words a search asks who said it, when, and what kind of message it is; and
/// what is typed is read as the server reads it ("a phrase", -not, or). The same on the
/// server, in a room it can read, as on the device, in an encrypted one.
#[tokio::test(flavor = "multi_thread")]
#[allow(clippy::too_many_lines)]
async fn a_search_holds_to_who_when_and_what_kind() {
    let Some(lab) = lab_url() else { return };
    let dir = tempfile::tempdir().unwrap();
    let store = StoreConfig {
        base: dir.path().to_str().unwrap().to_owned(),
        key: None,
    };
    let run = common::run();
    let (sefa_name, timo_name) = (format!("sefa{run}"), format!("timo{run}"));
    register(&lab, &sefa_name, "sefa-secret-1").await;
    let timo_id = register(&lab, &timo_name, "timo-secret-1").await;
    let (sefa, _gina_sub, _gina_rooms) = syncing(&store, &lab, &sefa_name, "sefa-secret-1").await;
    let (timo, _hugo_sub, mut timo_rooms) =
        syncing(&store, &lab, &timo_name, "timo-secret-1").await;

    for encrypted in [false, true] {
        let room = sefa
            .create_room(Some("Glazes"), &[timo_id.to_string()], encrypted, None)
            .await
            .unwrap();
        wait_for(&mut timo_rooms, "timo's invitation", |rooms| {
            find(rooms, &room).map(|_| ())
        })
        .await;
        timo.join_room(&room).await.unwrap();
        let (on_items, mut sefa_items) = channel::<Vec<TimelineItem>>();
        let sefa_timeline = sefa.open_timeline(&room, on_items).await.unwrap();
        let (on_items, mut timo_items) = channel::<Vec<TimelineItem>>();
        let timo_timeline = timo.open_timeline(&room, on_items).await.unwrap();

        // Four messages that say "kiln glaze", one after the other: Sefa's text, Timo's
        // link (written from www. on, which counts as one: asaroton #84 on the server's
        // side), Sefa's picture and Sefa's file.
        sefa_timeline
            .send_text("the kiln glaze is ready")
            .await
            .unwrap();
        wait_for(&mut timo_items, "sefa's text at timo", |items| {
            says(items, "the kiln glaze is ready")
        })
        .await;
        timo_timeline
            .send_text("kiln glaze notes at www.example.org/glaze")
            .await
            .unwrap();
        wait_for(&mut sefa_items, "timo's link at sefa", |items| {
            says(items, "kiln glaze notes at www.example.org/glaze")
        })
        .await;
        sefa_timeline
            .send_file(Attachment {
                filename: "tile.png".to_owned(),
                mime: "image/png".to_owned(),
                bytes: PICTURE.to_vec(),
                width: Some(64),
                height: Some(48),
                duration: None,
                caption: Some("kiln glaze test tile".to_owned()),
                thumbnail: None,
                voice: None,
            })
            .await
            .unwrap();
        sefa_timeline
            .send_file(Attachment {
                filename: "recipe.txt".to_owned(),
                mime: "text/plain".to_owned(),
                bytes: b"cone 6, two hours".to_vec(),
                width: None,
                height: None,
                duration: None,
                caption: Some("kiln glaze recipe".to_owned()),
                thumbnail: None,
                voice: None,
            })
            .await
            .unwrap();
        wait_for(
            &mut timo_items,
            "sefa's picture and file at timo",
            |items| {
                says(items, "kiln glaze test tile")?;
                says(items, "kiln glaze recipe")
            },
        )
        .await;

        // Without more, all four, latest first. (On the device within a moment: a message
        // that arrived before its key is unreadable until the key is there.)
        let none = SearchFilter::default();
        let started = std::time::Instant::now();
        let all = loop {
            let all = timo
                .search_room(&room, "kiln glaze", &none, None)
                .await
                .unwrap();
            if all.hits.len() >= 4 || started.elapsed() > TIMEOUT {
                break all;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        };
        assert_eq!(all.on_server, !encrypted, "{all:?}");
        assert_eq!(kinds(&all), ["file", "picture", "link", "text"], "{all:?}");
        assert_eq!(all.marks, ["kiln", "glaze"]);
        let picture_at = all.hits[1].timestamp;

        let found = async |text: &str, filter: SearchFilter| {
            kinds(&timo.search_room(&room, text, &filter, None).await.unwrap())
        };
        // Who said it.
        let by_hugo = SearchFilter {
            senders: vec![timo_id.to_string()],
            ..SearchFilter::default()
        };
        assert_eq!(found("kiln glaze", by_hugo).await, ["link"]);
        // Any attachment: the spec's `contains_url`, where the server searches.
        let attached = SearchFilter {
            kind: Some(SearchKind::Attachments),
            ..SearchFilter::default()
        };
        assert_eq!(found("kiln glaze", attached).await, ["file", "picture"]);

        // Where the server searches, only what it applies itself is offered: the spec's
        // `/search` knows nothing of periods, kinds or links, and a server that does not
        // say it takes the extension (net.oele.search_filters, asaroton #82) is not asked
        // for them; nor are its answers paged through to filter them here.
        let can = timo.search_abilities(Some(&room)).await.unwrap();
        // All of it where the device searches, or where the server says it takes it.
        let extended = common::advertises(&lab, "net.oele.search_filters").await;
        assert_eq!(can.period, encrypted || extended, "{can:?}");
        eprintln!(
            "filters of the {} room: {}",
            if encrypted { "encrypted" } else { "open" },
            if can.period { "all" } else { "the spec's" }
        );
        // A filter alone, without words: where the device searches, and where the server
        // says it takes that (net.oele.search_without_words, asaroton #83).
        let wordless = encrypted || common::advertises(&lab, "net.oele.search_without_words").await;
        assert_eq!(can.without_words, wordless, "{can:?}");
        let timos = SearchFilter {
            senders: vec![timo_id.to_string()],
            ..SearchFilter::default()
        };
        if wordless {
            assert_eq!(found("", timos).await, ["link"]);
            let (kind, wanted) = if can.period {
                (SearchKind::Pictures, vec!["picture"])
            } else {
                (SearchKind::Attachments, vec!["file", "picture"])
            };
            let alone = SearchFilter {
                kind: Some(kind),
                ..SearchFilter::default()
            };
            assert_eq!(found("", alone).await, wanted);
        } else {
            let refused = timo.search_room(&room, "", &timos, None).await;
            assert!(matches!(refused, Err(Error::Search(_))), "{refused:?}");
        }
        // Neither words nor a filter: nothing, and nothing is asked.
        let nothing = timo
            .search_room(&room, "  ", &SearchFilter::default(), None)
            .await
            .unwrap();
        assert!(nothing.hits.is_empty(), "{nothing:?}");
        if can.period {
            assert_eq!(
                can.kinds,
                [SearchKind::Pictures, SearchKind::Files, SearchKind::Links]
            );
            // What kind of message.
            for (kind, wanted) in [
                (SearchKind::Pictures, "picture"),
                (SearchKind::Files, "file"),
                (SearchKind::Links, "link"),
            ] {
                let filter = SearchFilter {
                    kind: Some(kind),
                    ..SearchFilter::default()
                };
                assert_eq!(found("kiln glaze", filter).await, [wanted], "{kind:?}");
            }
            // When: from the picture on, and before it.
            let from_picture = SearchFilter {
                after: Some(picture_at),
                ..SearchFilter::default()
            };
            assert_eq!(found("kiln glaze", from_picture).await, ["file", "picture"]);
            let before_picture = SearchFilter {
                before: Some(picture_at),
                ..SearchFilter::default()
            };
            assert_eq!(found("kiln glaze", before_picture).await, ["link", "text"]);
            // Together: Sefa's pictures, and Sefa's before the picture.
            let sefas_pictures = SearchFilter {
                senders: vec![sefa.user_id().to_string()],
                kind: Some(SearchKind::Pictures),
                ..SearchFilter::default()
            };
            assert_eq!(found("glaze", sefas_pictures).await, ["picture"]);
            let sefas_before = SearchFilter {
                senders: vec![sefa.user_id().to_string()],
                before: Some(picture_at),
                ..SearchFilter::default()
            };
            assert_eq!(found("glaze", sefas_before).await, ["text"]);
        } else {
            assert!(!encrypted, "the device can do it all: {can:?}");
            assert_eq!(can.kinds, [SearchKind::Attachments]);
            let period = SearchFilter {
                after: Some(picture_at),
                ..SearchFilter::default()
            };
            let refused = timo.search_room(&room, "kiln glaze", &period, None).await;
            assert!(matches!(refused, Err(Error::Search(_))), "{refused:?}");
            let pictures = SearchFilter {
                kind: Some(SearchKind::Pictures),
                ..SearchFilter::default()
            };
            let refused = timo.search_room(&room, "kiln glaze", &pictures, None).await;
            assert!(matches!(refused, Err(Error::Search(_))), "{refused:?}");
        }

        // What is typed, as the server reads it.
        let none = SearchFilter::default;
        assert_eq!(
            found("kiln -recipe", none()).await,
            ["picture", "link", "text"]
        );
        assert_eq!(found("\"glaze is ready\"", none()).await, ["text"]);
        assert_eq!(found("tile or recipe", none()).await, ["file", "picture"]);
        assert_eq!(found("glaze grout", none()).await, Vec::<&str>::new());
    }
}

/// Whether `items` hold a message, of text or with an attachment, that says `wanted`.
fn says(items: &[TimelineItem], wanted: &str) -> Option<()> {
    items
        .iter()
        .any(|item| {
            matches!(
                item,
                TimelineItem::Event {
                    body: EventBody::Text { text, .. } | EventBody::Media { text, .. },
                    ..
                } if text == wanted
            )
        })
        .then_some(())
}

/// Which of the four messages of a search about glazes were found, by what they say.
fn kinds(results: &smaltino_core::SearchResults) -> Vec<&'static str> {
    results
        .hits
        .iter()
        .map(|hit| match hit.text.as_str() {
            text if text.contains("tile") => "picture",
            text if text.contains("recipe") => "file",
            text if text.contains("www.") => "link",
            text if text.contains("ready") => "text",
            other => panic!("not one of the four: {other}"),
        })
        .collect()
}

/// A search on the device goes through what it holds; asked to, it loads the room's older
/// messages from the server, and then finds what was said before it held anything of it,
/// back to the room's start.
#[tokio::test(flavor = "multi_thread")]
async fn a_search_on_the_device_reaches_further_back() {
    let Some(lab) = lab_url() else { return };
    let dir = tempfile::tempdir().unwrap();
    let store = StoreConfig {
        base: dir.path().to_str().unwrap().to_owned(),
        key: None,
    };
    let run = common::run();
    let (saar_name, maud_name) = (format!("saar{run}"), format!("maud{run}"));
    register(&lab, &saar_name, "saar-secret-1").await;
    let maud_id = register(&lab, &maud_name, "maud-secret-1").await;
    let (saar, _ines_sub, _ines_rooms) = syncing(&store, &lab, &saar_name, "saar-secret-1").await;
    let (maud, _joop_sub, mut maud_rooms) =
        syncing(&store, &lab, &maud_name, "maud-secret-1").await;
    let room = saar
        .create_room(Some("Archive"), &[maud_id.to_string()], true, None)
        .await
        .unwrap();
    wait_for(&mut maud_rooms, "maud's invitation", |rooms| {
        find(rooms, &room).map(|_| ())
    })
    .await;
    maud.join_room(&room).await.unwrap();
    wait_for(&mut maud_rooms, "maud in the room", |rooms| {
        find(rooms, &room)
            .filter(|r| r.membership == Membership::Joined)
            .map(|_| ())
    })
    .await;

    // While Maud's device is away, Saar says something to find and then a good deal more.
    maud.stop_sync().await;
    let mut handout = common::Handout::open(&lab, &token(&maud), &room).await;
    let (on_items, mut saar_items) = channel::<Vec<TimelineItem>>();
    let saar_timeline = saar.open_timeline(&room, on_items).await.unwrap();
    saar_timeline
        .send_text("the ancient kiln is ours")
        .await
        .unwrap();
    for n in 1..=HISTORY {
        saar_timeline
            .send_text(&format!("filler {n}"))
            .await
            .unwrap();
    }
    let last = format!("filler {HISTORY}");
    wait_while_sending(&mut saar_items, "saar's messages on the server", |items| {
        is_sent(items, &last)
    })
    .await;
    // Meanwhile Maud read all of it elsewhere. (Otherwise her device, back, would page back
    // to her receipt to count what is unread, unread_gaps.rs, and so as far as the first
    // message, which a search would then find before it was asked to look further: more
    // often the slower the server, as the lab's Lattice on 25 November.)
    let last_id = saar_items
        .borrow()
        .iter()
        .find_map(|item| match item {
            TimelineItem::Event {
                event_id: Some(id), ..
            } if text_of(item) == Some(&last) => Some(id.clone()),
            _ => None,
        })
        .unwrap();
    reqwest::Client::new()
        .post(format!(
            "{lab}/_matrix/client/v3/rooms/{room}/receipt/m.read/{last_id}"
        ))
        .bearer_auth(token(&maud))
        .json(&serde_json::json!({}))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap();
    // Both handed out before her device is back, so that its first answer has the receipt
    // beside the latest message. Without it, the receipt could come an answer later (another
    // test's receipt still being written held it back) and her device paged back meanwhile,
    // as far as the first message (on Synapse with the machine busy, 2026-12-12).
    handout.events(&[&last_id]).await;
    handout.receipt(maud_id.as_str(), &last_id).await;

    // Back, Maud's device gets the latest of it and not the rest: a search there does not
    // find what it does not hold.
    maud.start_sync().await;
    wait_for(&mut maud_rooms, "the latest message at maud", |rooms| {
        find(rooms, &room)
            .and_then(|r| r.latest.as_ref())
            .filter(|latest| latest.text == last)
            .map(|_| ())
    })
    .await;
    let none = SearchFilter::default();
    let before = maud
        .search_room(&room, "ancient", &none, None)
        .await
        .unwrap();
    assert!(!before.on_server && before.hits.is_empty(), "{before:?}");
    assert!(!before.whole_history_here, "{before:?}");

    // Further back, it does, and it holds all of the room.
    maud.search_further_back(Some(&room)).await.unwrap();
    let after = maud
        .search_room(&room, "ancient", &none, None)
        .await
        .unwrap();
    let texts: Vec<&str> = after.hits.iter().map(|hit| hit.text.as_str()).collect();
    assert_eq!(texts, ["the ancient kiln is ours"], "{after:?}");
    assert!(after.whole_history_here, "{after:?}");
    assert!(after.looked_through > before.looked_through, "{after:?}");
    // And so in a search of all rooms.
    let everywhere = maud.search_all("ancient", &none, None).await.unwrap();
    assert_eq!(everywhere.hits.len(), 1, "{everywhere:?}");
    assert!(everywhere.whole_history_here, "{everywhere:?}");
}

/// A search further back goes over a chunk of the device's history that restarts left
/// empty, and finds what was said before it and after it, each once, back to the room's
/// start. Ann's device holds the newest of a room's messages, and those back to her joining
/// (it fills the gap before them to count what is unread); it is closed while thirty more
/// are said, and after a restart fills the gap before the newest of those: what it held
/// newest comes again from the server, and the SDK takes it out of its old place, which
/// leaves a chunk with nothing in it in the store. After another restart, a search further
/// back goes through the store over that chunk (the SDK's log says "reloaded chunk from
/// disk (0 items)", on both lab servers), and on to the server for what was said before Ann
/// came. matrix-sdk 0.21.0 skips such chunks in a back-pagination (#7620); before, one that
/// reloaded such a chunk said it brought nothing without being at the start, and a search
/// that stopped there never reached the server. Smaltino's search counts only what it did
/// not hold and asks again until the room's start, so this passed without the skip too
/// (tried on 0.21.0 with it taken out).
#[tokio::test(flavor = "multi_thread")]
#[allow(clippy::too_many_lines)] // one story, told in order
async fn a_search_further_back_goes_over_chunks_left_empty() {
    let Some(lab) = lab_url() else { return };
    let dir = tempfile::tempdir().unwrap();
    let store = StoreConfig {
        base: dir.path().to_str().unwrap().to_owned(),
        key: None,
    };
    let run = common::run();
    let (ann_name, bob_name) = (format!("quarryann{run}"), format!("quarrybob{run}"));
    let ann = register(&lab, &ann_name, "ann-secret-1").await;
    register(&lab, &bob_name, "bob-secret-1").await;
    let ann_token = api_login(&lab, &ann_name, "ann-secret-1").await;
    let bob_token = api_login(&lab, &bob_name, "bob-secret-1").await;
    // Encrypted, so that the device searches it and not the server. (Bob's messages come
    // over the plain API, unencrypted: a search here reads them all the same.)
    let room = api_create_encrypted_room(&lab, &bob_token, "Quarry", &ann).await;
    let say = |n: usize| {
        if [12, 30, 45].contains(&n) {
            format!("line {n}, of quartz")
        } else {
            format!("line {n}")
        }
    };
    let latest_is = |rooms: &[RoomSummary], text: &str| {
        find(rooms, &room)
            .and_then(|r| r.latest.as_ref())
            .filter(|latest| latest.text == text)
            .map(|_| ())
    };

    // Before Ann comes in: the oldest that is found, and more than a page of the gap's
    // filling after it, so that her device has it only from a search further back.
    api_say(&lab, &bob_token, &room, "before 1, of quartz").await;
    for n in 2..=36 {
        api_say(&lab, &bob_token, &room, &format!("before {n}")).await;
    }
    api_join(&lab, &ann_token, &room).await;

    // The newest of thirty from the list, and back to her joining.
    for n in 1..=30 {
        api_say(&lab, &bob_token, &room, &say(n)).await;
    }
    let (app, sub, mut rooms) = syncing(&store, &lab, &ann_name, "ann-secret-1").await;
    wait_for(&mut rooms, "line 30 in the list", |rooms| {
        latest_is(rooms, &say(30))
    })
    .await;
    gap_before_unread_filled(&app, "the gap after the sign-in filled").await;
    let session = put_away(app, sub).await;

    // Thirty more while closed: after a restart the newest of those, after a gap that is
    // filled back to her joining, which leaves the chunk line 30 was in empty.
    let http = reqwest::Client::new();
    let mut newest = String::new();
    for n in 31..=60 {
        newest = api_say_id(&http, &lab, &bob_token, &room, &say(n)).await;
    }
    let app = App::restore(session, None).await.unwrap();
    let (on_rooms, mut rooms) = channel::<Vec<RoomSummary>>();
    let sub = app.subscribe_rooms(Box::new(move |list| on_rooms(list.rooms)));
    app.start_sync().await;
    wait_for(&mut rooms, "line 60 in the list", |rooms| {
        latest_is(rooms, &say(60))
    })
    .await;
    gap_before_unread_filled(&app, "the gap after the restart filled").await;
    let session = put_away(app, sub).await;
    let empty = empty_chunks_in_store(&session.store, &room).await;
    assert!(empty > 0, "no chunk was left empty in the store");

    // She read all of it elsewhere: after another restart the device has nothing to fill,
    // and holds the newest chunk alone. (Handed out before it is back, so that its first
    // answer has the receipt beside the latest message.)
    let mut handout = common::Handout::open(&lab, &ann_token, &room).await;
    http.post(format!(
        "{lab}/_matrix/client/v3/rooms/{room}/receipt/m.read/{newest}"
    ))
    .bearer_auth(&ann_token)
    .json(&serde_json::json!({}))
    .send()
    .await
    .unwrap()
    .error_for_status()
    .unwrap();
    handout.receipt(ann.as_str(), &newest).await;
    let app = App::restore(session, None).await.unwrap();
    let (on_rooms, mut rooms) = channel::<Vec<RoomSummary>>();
    let _sub = app.subscribe_rooms(Box::new(move |list| on_rooms(list.rooms)));
    app.start_sync().await;
    wait_for(&mut rooms, "the room after the second restart", |rooms| {
        latest_is(rooms, &say(60))
    })
    .await;
    gap_before_unread_filled(&app, "the answer after the second restart taken in").await;
    assert_eq!(app.gaps_filled().1, 0, "the device paged back by itself");

    // What it holds: back to her joining, the moved line 30 once.
    let none = SearchFilter::default();
    let found = |results: &smaltino_core::SearchResults| -> Vec<String> {
        results.hits.iter().map(|hit| hit.text.clone()).collect()
    };
    let before = app.search_room(&room, "quartz", &none, None).await.unwrap();
    assert!(!before.on_server, "{before:?}");
    assert_eq!(found(&before), [say(45), say(30), say(12)], "{before:?}");
    assert!(!before.whole_history_here, "{before:?}");

    // Further back, through the store over the empty chunk, and on from the server to the
    // room's start: every message once, thirty-six before she came and sixty after.
    app.search_further_back(Some(&room)).await.unwrap();
    assert_eq!(app.gaps_filled().1, 0, "the device paged back by itself");
    let oldest = "before 1, of quartz".to_owned();
    let after = app.search_room(&room, "quartz", &none, None).await.unwrap();
    assert_eq!(
        found(&after),
        [say(45), say(30), say(12), oldest.clone()],
        "{after:?}"
    );
    assert!(after.whole_history_here, "{after:?}");
    assert_eq!(after.looked_through, 96, "{after:?}");
    // And so in a search of all rooms.
    let everywhere = app.search_all("quartz", &none, None).await.unwrap();
    assert_eq!(
        found(&everywhere),
        [say(45), say(30), say(12), oldest],
        "{everywhere:?}"
    );
    assert!(everywhere.whole_history_here, "{everywhere:?}");
}

/// Asks how a room is kept until `check` holds, which follows a change with the next sync.
async fn until_kept(
    app: &App,
    room: &str,
    what: &str,
    check: impl Fn(&Tending) -> bool,
) -> Tending {
    let started = std::time::Instant::now();
    loop {
        let kept = app.tending(room).await.unwrap();
        if check(&kept) {
            return kept;
        }
        assert!(
            started.elapsed() < TIMEOUT,
            "timed out waiting for {what}: {kept:?}"
        );
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

/// How one keeps a room for oneself: among the favourites, marked as unread, heard of in
/// full, in part or not at all. The server keeps each, and the list follows.
#[tokio::test(flavor = "multi_thread")]
#[allow(clippy::too_many_lines)] // one story, told in order
async fn a_room_is_kept_as_its_user_likes() {
    let Some(lab) = lab_url() else { return };
    let dir = tempfile::tempdir().unwrap();
    let store = StoreConfig {
        base: dir.path().to_str().unwrap().to_owned(),
        key: None,
    };
    let run = common::run();
    let name = format!("tilda{run}");
    register(&lab, &name, "tilda-secret-1").await;
    let (tess, _sub, mut rooms) = syncing(&store, &lab, &name, "tilda-secret-1").await;
    let room = tess
        .create_room(Some("Shelf"), &[], true, None)
        .await
        .unwrap();
    wait_for(&mut rooms, "the room in the list", |list| {
        find(list, &room).map(|_| ())
    })
    .await;

    // As a room comes: no favourite, not marked, heard of in full; its maker may delete
    // what others write in it.
    // (What its maker may do is known once the room's rules have come with sync; what
    // was chosen once the server's word on it has.)
    let kept = until_kept(&tess, &room, "its maker may delete", |kept| {
        kept.may_delete_others
    })
    .await;
    assert!(!kept.favourite && !kept.marked_unread);
    assert_eq!(kept.notifying, Some(Notifying::All));

    tess.set_favourite(&room, true).await.unwrap();
    wait_for(&mut rooms, "the room among the favourites", |list| {
        find(list, &room)?.is_favourite.then_some(())
    })
    .await;
    assert!(tess.tending(&room).await.unwrap().favourite);

    tess.mark_room_unread(&room, true).await.unwrap();
    wait_for(&mut rooms, "the room marked as unread", |list| {
        find(list, &room)?.marked_unread.then_some(())
    })
    .await;
    tess.mark_room_unread(&room, false).await.unwrap();
    wait_for(&mut rooms, "the room marked as read", |list| {
        (!find(list, &room)?.marked_unread).then_some(())
    })
    .await;

    // Marked as unread again, it is read by being opened: the mark goes with that too.
    tess.mark_room_unread(&room, true).await.unwrap();
    wait_for(&mut rooms, "the room marked as unread again", |list| {
        find(list, &room)?.marked_unread.then_some(())
    })
    .await;
    let (on_items, _items) = channel::<Vec<TimelineItem>>();
    let shelf = tess.open_timeline(&room, on_items).await.unwrap();
    shelf.mark_as_read().await.unwrap();
    wait_for(&mut rooms, "the mark gone once the room is read", |list| {
        (!find(list, &room)?.marked_unread).then_some(())
    })
    .await;
    drop(shelf);

    until_kept(
        &tess,
        &room,
        "the account default, with no choice yet",
        |kept| {
            kept.notifying == Some(Notifying::All)
                && kept.default_notifying == Some(Notifying::All)
                && kept.room_notifying.is_none()
        },
    )
    .await;
    // Muted, the list says so (it marks the room); heard of again, it no longer does.
    for how in [Notifying::Mute, Notifying::Mentions, Notifying::All] {
        tess.set_notifying(&room, how).await.unwrap();
        until_kept(&tess, &room, "the choice of how much to hear", |kept| {
            kept.notifying == Some(how)
                && kept.room_notifying == Some(how)
                && kept.default_notifying == Some(Notifying::All)
        })
        .await;
        wait_for(&mut rooms, "the list to say whether it is muted", |list| {
            (find(list, &room)?.is_muted == (how == Notifying::Mute)).then_some(())
        })
        .await;
    }
    // Even a choice equal to the default can be removed. Reset is also safe to repeat.
    for _ in 0..2 {
        assert_eq!(tess.reset_notifying(&room).await.unwrap(), Notifying::All);
        assert_eq!(tess.tending(&room).await.unwrap().room_notifying, None);
    }
    // Muted, and unmuted as Element X's head button does: back to what the account gives a
    // room of its kind (every message, here), with no rule of the room's own left; heard of
    // in part before it was muted makes no difference.
    for before in [Notifying::All, Notifying::Mentions] {
        tess.set_notifying(&room, before).await.unwrap();
        tess.set_notifying(&room, Notifying::Mute).await.unwrap();
        until_kept(&tess, &room, "the room muted", |kept| {
            kept.notifying == Some(Notifying::Mute)
        })
        .await;
        assert_eq!(tess.unmute_room(&room).await.unwrap(), Notifying::All);
        until_kept(&tess, &room, "the room unmuted", |kept| {
            kept.notifying == Some(Notifying::All)
        })
        .await;
    }
    // Muted and unmuted at once, as from the choice under the room info's head and Unmute
    // in the head right after it: the second waits for the first to be back, and the room
    // ends unmuted.
    let (muted, unmuted) = tokio::join!(
        tess.set_notifying(&room, Notifying::Mute),
        tess.unmute_room(&room)
    );
    muted.unwrap();
    assert_eq!(unmuted.unwrap(), Notifying::All);
    until_kept(&tess, &room, "the room unmuted after all", |kept| {
        kept.notifying == Some(Notifying::All)
    })
    .await;
    // A reset made while a mute is still being set waits for it, too.
    let (muted, reset) = tokio::join!(
        biased;
        tess.set_notifying(&room, Notifying::Mute),
        tess.reset_notifying(&room)
    );
    muted.unwrap();
    assert_eq!(reset.unwrap(), Notifying::All);
    assert_eq!(tess.tending(&room).await.unwrap().room_notifying, None);
    // Put aside as of low priority: no longer a favourite; and a favourite again, no
    // longer of low priority.
    tess.set_low_priority(&room, true).await.unwrap();
    wait_for(&mut rooms, "the room of low priority", |list| {
        let summary = find(list, &room)?;
        (summary.is_low_priority && !summary.is_favourite).then_some(())
    })
    .await;
    assert!(tess.tending(&room).await.unwrap().low_priority);
    tess.set_favourite(&room, true).await.unwrap();
    wait_for(
        &mut rooms,
        "the room a favourite, not of low priority",
        |list| {
            let summary = find(list, &room)?;
            (summary.is_favourite && !summary.is_low_priority).then_some(())
        },
    )
    .await;
    tess.set_low_priority(&room, true).await.unwrap();
    tess.set_low_priority(&room, false).await.unwrap();
    wait_for(&mut rooms, "the room neither", |list| {
        let summary = find(list, &room)?;
        (!summary.is_favourite && !summary.is_low_priority).then_some(())
    })
    .await;
    tess.set_favourite(&room, false).await.unwrap();
    wait_for(&mut rooms, "the room no favourite any more", |list| {
        (!find(list, &room)?.is_favourite).then_some(())
    })
    .await;
}

/// A room that is there to be joined: found in what the server lists as public, where it
/// keeps such a list, and joined by its address.
#[tokio::test(flavor = "multi_thread")]
async fn a_public_room_is_found_and_joined_by_its_address() {
    let Some(lab) = lab_url() else { return };
    let dir = tempfile::tempdir().unwrap();
    let store = StoreConfig {
        base: dir.path().to_str().unwrap().to_owned(),
        key: None,
    };
    let run = common::run();
    let (una_name, vera_name) = (format!("una{run}"), format!("vera{run}"));
    let una_id = register(&lab, &una_name, "una-secret-1").await;
    register(&lab, &vera_name, "vera-secret-1").await;
    let token = api_login(&lab, &una_name, "una-secret-1").await;
    let name = format!("Glaze swap {run}");
    let alias = format!("glaze-swap-{run}");
    let room = api_create_public_room(&lab, &token, &name, &alias).await;
    let address = format!("#{alias}:{}", una_id.server_name());
    let (vera, _sub, mut rooms) = syncing(&store, &lab, &vera_name, "vera-secret-1").await;

    // The lab's Synapse lists nothing as public, whatever is made so; where there is a
    // list, the room is in it under its name, not yet joined.
    let mut listed = Vec::new();
    for _ in 0..20 {
        listed = vera.public_rooms(Some(&name), None).await.unwrap();
        if !listed.is_empty() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    if let Some(found) = listed.first() {
        assert_eq!(found.id, room);
        assert_eq!(found.name.as_deref(), Some(name.as_str()));
        assert_eq!(found.alias.as_deref(), Some(address.as_str()));
        assert!(!found.joined);
        assert_eq!(found.members, 1);
    }

    // What is no address is said to be none, before the server is asked anything.
    assert!(matches!(
        vera.join("glaze swap").await,
        Err(smaltino_core::Error::NotARoomAddress(_))
    ));
    assert!(matches!(
        vera.room_preview("glaze swap").await,
        Err(smaltino_core::Error::NotARoomAddress(_))
    ));
    // Looked at before it is joined: its name, address, how many are in it, open to all.
    let seen = vera.room_preview(&address).await.unwrap();
    assert_eq!(seen.id, room);
    assert_eq!(seen.name.as_deref(), Some(name.as_str()));
    assert_eq!(seen.alias.as_deref(), Some(address.as_str()));
    assert_eq!(seen.members, 1);
    assert_eq!(seen.access, smaltino_core::Access::Open);
    assert!(!seen.is_space);
    assert!(!seen.joined);
    assert_eq!(vera.join(&address).await.unwrap(), room);
    wait_for(&mut rooms, "the joined room in the list", |list| {
        (find(list, &room)?.membership == Membership::Joined).then_some(())
    })
    .await;
    if !listed.is_empty() {
        let again = vera.public_rooms(Some(&name), None).await.unwrap();
        assert!(again.first().is_some_and(|found| found.joined));
    }
    // And looked at again, it is one the user is in, with two people now.
    let seen = vera.room_preview(&room).await.unwrap();
    assert!(seen.joined);
    assert_eq!(seen.members, 2);
}

/// An invitation is shown with what the room is: its topic and how many are in it, as the
/// room's summary tells the one invited (asked of the server, as the SDK holds neither for a
/// room it is only invited to), and who invited. Muted or not is only said of a room one is in.
#[tokio::test(flavor = "multi_thread")]
async fn an_invitation_tells_what_the_room_is() {
    let Some(lab) = lab_url() else { return };
    let dir = tempfile::tempdir().unwrap();
    let store = StoreConfig {
        base: dir.path().to_str().unwrap().to_owned(),
        key: None,
    };
    let run = common::run();
    let (host_name, guest_name, third_name) = (
        format!("lchost{run}"),
        format!("lcguest{run}"),
        format!("lcthird{run}"),
    );
    let host_id = register(&lab, &host_name, "lchost-secret-1").await;
    let guest_id = register(&lab, &guest_name, "lcguest-secret-1").await;
    let third_id = register(&lab, &third_name, "lcthird-secret-1").await;
    let (host, _host_sub, mut host_rooms) =
        syncing(&store, &lab, &host_name, "lchost-secret-1").await;
    let (guest, _guest_sub, mut guest_rooms) =
        syncing(&store, &lab, &guest_name, "lcguest-secret-1").await;
    let (third, _third_sub, mut third_rooms) =
        syncing(&store, &lab, &third_name, "lcthird-secret-1").await;

    let name = format!("Kiln rota {run}");
    let topic = "Who fires the kiln on which day";
    let room = host
        .create_room(Some(&name), &[third_id.to_string()], true, None)
        .await
        .unwrap();
    host.set_room_topic(&room, topic).await.unwrap();
    wait_for(&mut third_rooms, "the third's invitation", |rooms| {
        find(rooms, &room)
            .filter(|r| r.membership == Membership::Invited)
            .map(|_| ())
    })
    .await;
    third.join_room(&room).await.unwrap();
    wait_for(&mut host_rooms, "the room with two in it", |rooms| {
        find(rooms, &room)
            .filter(|r| r.member_count == 2)
            .map(|_| ())
    })
    .await;
    host.invite(&room, guest_id.as_str()).await.unwrap();

    // (Who invited comes with the invitation's own state, which can follow the room itself.)
    let invitation = wait_for(&mut guest_rooms, "the guest's invitation", |rooms| {
        find(rooms, &room)
            .filter(|r| r.membership == Membership::Invited && r.inviter.is_some())
            .cloned()
    })
    .await;
    let inviter = invitation.inviter.expect("who invited");
    assert_eq!(inviter.user_id, host_id.as_str());
    assert!(!invitation.is_muted);
    // What the room is, as the one invited may be told before joining.
    let mut seen = guest.room_preview(&room).await.unwrap();
    for _ in 0..50 {
        if seen.members == 2 && seen.topic.is_some() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
        seen = guest.room_preview(&room).await.unwrap();
    }
    assert_eq!(seen.id, room);
    assert_eq!(seen.name.as_deref(), Some(name.as_str()));
    assert_eq!(seen.topic.as_deref(), Some(topic));
    assert_eq!(seen.members, 2);
    assert_eq!(seen.access, smaltino_core::Access::Invited);
    assert!(!seen.joined);

    let own = guest
        .create_room(Some("My kiln"), &[], false, None)
        .await
        .unwrap();
    wait_for(&mut guest_rooms, "joined and invited rooms", |rooms| {
        (find(rooms, &own).is_some() && find(rooms, &room).is_some()).then_some(())
    })
    .await;
    let (notify, mut filtered) = channel::<RoomList>();
    let selected =
        guest.subscribe_filtered_rooms(vec![RoomListFilter::Invitations], None, "", notify);
    wait_for(&mut filtered, "only pending invitations", |list| {
        assert!(
            list.rooms
                .iter()
                .all(|r| r.membership == Membership::Invited)
        );
        (list.rooms.len() == 1 && list.rooms[0].id == room).then_some(())
    })
    .await;
    selected.set_filter(vec![], None);
    wait_for(&mut filtered, "clear also restores joined rooms", |list| {
        (list.rooms.len() == 2 && list.rooms.iter().any(|r| r.id == own)).then_some(())
    })
    .await;
}

/// A public room made with an address, as the clients propose one from its name: anyone may
/// join it, by that address, and it is the room's. Another room cannot have the same, and
/// one that cannot be an address is not sent; either is an error of its own, which the
/// clients say beside the address.
#[tokio::test(flavor = "multi_thread")]
async fn a_public_room_is_made_with_an_address_and_found_by_it() {
    let Some(lab) = lab_url() else { return };
    let dir = tempfile::tempdir().unwrap();
    let store = StoreConfig {
        base: dir.path().to_str().unwrap().to_owned(),
        key: None,
    };
    let run = common::run();
    let (wout_name, xan_name) = (format!("woutpub{run}"), format!("xana{run}"));
    let wout_id = register(&lab, &wout_name, "woutpub-secret-1").await;
    register(&lab, &xan_name, "xana-secret-1").await;
    let (wout, _wout_sub, _wout_rooms) =
        syncing(&store, &lab, &wout_name, "woutpub-secret-1").await;
    let (xana, _xana_sub, mut xana_rooms) = syncing(&store, &lab, &xan_name, "xana-secret-1").await;

    let name = format!("Raku Firing {run}");
    let part = smaltino_core::room_address_proposal(&name);
    assert_eq!(part, format!("raku-firing-{run}"));
    let address = format!("#{part}:{}", wout_id.server_name());
    let room = wout
        .create_room_with(Some(&name), &[], false, None, true, Some(&part))
        .await
        .unwrap();

    // Someone who is not invited finds it by its address, and joins it.
    let seen = xana.room_preview(&address).await.unwrap();
    assert_eq!(seen.id, room);
    assert_eq!(seen.alias.as_deref(), Some(address.as_str()));
    assert_eq!(seen.access, smaltino_core::Access::Open);
    assert_eq!(xana.join(&address).await.unwrap(), room);
    wait_for(&mut xana_rooms, "the room joined by its address", |list| {
        (find(list, &room)?.membership == Membership::Joined).then_some(())
    })
    .await;
    // Its settings say so, once this device has the room's state: anyone may join, by
    // that address.
    let settled = |room: String, joining: Joining, address: Option<String>| {
        let wout = &wout;
        async move {
            let mut now = wout.room_settings(&room).await.unwrap();
            for _ in 0..50 {
                if now.joining == joining && now.address == address {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(100)).await;
                now = wout.room_settings(&room).await.unwrap();
            }
            assert_eq!((now.joining, now.address), (joining, address), "{room}");
        }
    };
    settled(room.clone(), Joining::Anyone, Some(address.clone())).await;

    // The same address again: taken, and said so.
    let again = wout
        .create_room_with(Some(&name), &[], false, None, true, Some(&part))
        .await;
    assert!(
        matches!(&again, Err(Error::RoomAddressTaken(taken)) if *taken == address),
        "{again:?}"
    );
    // One that cannot be an address is not sent at all.
    for wrong in ["Raku Firing", "raku:firing", "raku/firing"] {
        let made = wout
            .create_room_with(Some(&name), &[], false, None, true, Some(wrong))
            .await;
        assert!(
            matches!(made, Err(Error::RoomAddressInvalid(_))),
            "{wrong:?}: {made:?}"
        );
    }

    // A public room may be made without an address; a private one with one, which only
    // those invited may then use.
    let open = wout
        .create_room_with(Some("Open studio"), &[], false, None, true, None)
        .await
        .unwrap();
    settled(open, Joining::Anyone, None).await;
    let notes = format!("glaze-notes-{run}");
    let kept = wout
        .create_room_with(Some("Glaze notes"), &[], true, None, false, Some(&notes))
        .await
        .unwrap();
    let notes = format!("#{notes}:{}", wout_id.server_name());
    settled(kept, Joining::Invited, Some(notes.clone())).await;
    assert!(xana.join(&notes).await.is_err());
}

/// An explicit room choice survives changes of the account default on another
/// device. After reset the same room follows those changes again.
#[tokio::test(flavor = "multi_thread")]
async fn a_room_follows_the_account_again_after_reset() {
    let Some(lab) = lab_url() else { return };
    let dir = tempfile::tempdir().unwrap();
    let store = StoreConfig {
        base: dir.path().to_str().unwrap().to_owned(),
        key: None,
    };
    let name = format!("hester{}", common::run());
    register(&lab, &name, "hester-secret-1").await;
    let (app, _sub, mut rooms) = syncing(&store, &lab, &name, "hester-secret-1").await;
    let room = app
        .create_room(Some("Stoneware"), &[], false, None)
        .await
        .unwrap();
    wait_for(&mut rooms, "the new room", |list| {
        find(list, &room).map(|_| ())
    })
    .await;
    let (other, _other_sub, mut elsewhere) = syncing(&store, &lab, &name, "hester-secret-1").await;
    wait_for(&mut elsewhere, "the room on both devices", |list| {
        find(list, &room).map(|_| ())
    })
    .await;
    let check = async |device: &App, default: Notifying, choice: Option<Notifying>| {
        until_kept(
            device,
            &room,
            "the default and the room's own choice",
            |m| {
                m.default_notifying == Some(default)
                    && m.room_notifying == choice
                    && m.notifying == Some(choice.unwrap_or(default))
            },
        )
        .await;
    };
    check(&app, Notifying::All, None).await;
    app.set_notifying(&room, Notifying::All).await.unwrap();
    check(&other, Notifying::All, Some(Notifying::All)).await;
    other
        .set_default_hearing(true, Notifying::Mentions)
        .await
        .unwrap();
    check(&app, Notifying::Mentions, Some(Notifying::All)).await;
    assert_eq!(
        app.reset_notifying(&room).await.unwrap(),
        Notifying::Mentions
    );
    check(&other, Notifying::Mentions, None).await;
    other
        .set_default_hearing(true, Notifying::All)
        .await
        .unwrap();
    check(&app, Notifying::All, None).await;
}

/// What is heard of across the account: every message or only mentions, apart for
/// conversations of two and groups; "@room"; invitations; keywords. Kept on the server, so
/// another device of the account has the same.
#[tokio::test(flavor = "multi_thread")]
async fn what_is_heard_of_across_the_account() {
    let Some(lab) = lab_url() else { return };
    let dir = tempfile::tempdir().unwrap();
    let store = StoreConfig {
        base: dir.path().to_str().unwrap().to_owned(),
        key: None,
    };
    let name = format!("hedda{}", common::run());
    register(&lab, &name, "hedda-secret-1").await;
    let (app, _sub, _rooms) = syncing(&store, &lab, &name, "hedda-secret-1").await;

    // As a new account comes: everything heard of.
    let mut heard = app.hearing().await.unwrap();
    for _ in 0..50 {
        if heard.room_mentions {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
        heard = app.hearing().await.unwrap();
    }
    assert_eq!(heard.one_to_one, Notifying::All);
    assert_eq!(heard.groups, Notifying::All);
    assert!(heard.room_mentions && heard.invitations);
    assert_eq!(heard.keywords, Vec::<String>::new());

    // Groups only for mentions; conversations of two as they were.
    let heard = app
        .set_default_hearing(false, Notifying::Mentions)
        .await
        .unwrap();
    assert_eq!(heard.groups, Notifying::Mentions);
    assert_eq!(heard.one_to_one, Notifying::All);
    let heard = app.set_room_mentions_heard(false).await.unwrap();
    assert!(!heard.room_mentions);
    let heard = app.set_invitations_heard(false).await.unwrap();
    assert!(!heard.invitations);
    // A keyword, once however often it is given, and without the spaces around it.
    app.add_keyword("kiln").await.unwrap();
    let heard = app.add_keyword(" kiln ").await.unwrap();
    assert_eq!(heard.keywords, ["kiln"]);

    // Another device of the account hears of the same.
    let (other, _other_sub, _other_rooms) = syncing(&store, &lab, &name, "hedda-secret-1").await;
    let mut there = other.hearing().await.unwrap();
    for _ in 0..100 {
        if there.groups == Notifying::Mentions && !there.keywords.is_empty() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
        there = other.hearing().await.unwrap();
    }
    assert_eq!(there.groups, Notifying::Mentions);
    assert!(!there.room_mentions && !there.invitations);
    assert_eq!(there.keywords, ["kiln"]);

    // And all back as it was. Each change answers with the rules as the device has them
    // then, and a sync that was on its way with an older copy of them can still put that
    // in their place for a moment (seen under the soak's load against Synapse), until the
    // next one brings the newest: so this waits for them, as above.
    app.set_default_hearing(false, Notifying::All)
        .await
        .unwrap();
    app.set_room_mentions_heard(true).await.unwrap();
    app.set_invitations_heard(true).await.unwrap();
    let mut heard = app.remove_keyword("kiln").await.unwrap();
    for _ in 0..100 {
        if heard.groups == Notifying::All
            && heard.room_mentions
            && heard.invitations
            && heard.keywords.is_empty()
        {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
        heard = app.hearing().await.unwrap();
    }
    assert_eq!(heard.groups, Notifying::All);
    assert!(heard.room_mentions && heard.invitations);
    assert_eq!(heard.keywords, Vec::<String>::new());
}

/// The account's password changed after the one it had (a wrong one refused), and the
/// account deleted after its password: nobody signs in to it again. An account with a
/// password here has no page of its server's to be managed at.
#[tokio::test(flavor = "multi_thread")]
async fn a_password_changed_and_an_account_deleted() {
    let Some(lab) = lab_url() else { return };
    let dir = tempfile::tempdir().unwrap();
    let store = StoreConfig {
        base: dir.path().to_str().unwrap().to_owned(),
        key: None,
    };
    let name = format!("olav{}", common::run());
    register(&lab, &name, "olav-secret-1").await;
    let (olav, _sub, _rooms) = syncing(&store, &lab, &name, "olav-secret-1").await;
    assert_eq!(olav.account_page().await, None);

    let wrong = olav
        .change_password("not the password", "olav-secret-2")
        .await;
    assert!(
        matches!(wrong, Err(smaltino_core::Error::WrongPassword)),
        "{wrong:?}"
    );
    olav.change_password("olav-secret-1", "olav-secret-2")
        .await
        .unwrap();
    // The new one signs in; the old one no more.
    assert!(
        App::login(&store, &lab, &name, "olav-secret-1", "core test")
            .await
            .is_err()
    );
    let again = App::login(&store, &lab, &name, "olav-secret-2", "core test")
        .await
        .unwrap();

    let wrong = again.delete_account("olav-secret-1", false).await;
    assert!(
        matches!(wrong, Err(smaltino_core::Error::WrongPassword)),
        "{wrong:?}"
    );
    again.delete_account("olav-secret-2", true).await.unwrap();
    assert!(
        App::login(&store, &lab, &name, "olav-secret-2", "core test")
            .await
            .is_err()
    );
}

/// No leave after a refused report, no second report on a partial failure, and
/// no leave if the invitation became a joined room while the report was pending.
#[tokio::test(flavor = "multi_thread")]
async fn reporting_an_invited_room_only_declines_that_invitation() {
    let Some(lab) = lab_url() else { return };
    let proxy = Proxy::start(&lab);
    let dir = tempfile::tempdir().unwrap();
    let store = StoreConfig {
        base: dir.path().to_str().unwrap().to_owned(),
        key: None,
    };
    let run = common::run();
    let (a, b) = (format!("ann{run}"), format!("bo{run}"));
    let id = register(&lab, &a, "ann-secret-1").await;
    let sender = register(&lab, &b, "bo-secret-1").await;
    let (ann, _sub, mut rooms) = syncing(&store, proxy.url(), &a, "ann-secret-1").await;
    let (bo, _other, _list) = syncing(&store, &lab, &b, "bo-secret-1").await;
    let posts =
        serde_json::json!({"method":"POST", "path":"/rooms/[^/]+/(report|leave)$", "bodies":true});
    let invite = async |name: &str, rooms: &mut watch::Receiver<Vec<RoomSummary>>| {
        let room = bo
            .create_room(Some(name), &[id.to_string()], false, None)
            .await
            .unwrap();
        wait_for(rooms, "the invitation", |list| {
            find(list, &room)
                .filter(|r| r.membership == Membership::Invited)
                .map(|_| ())
        })
        .await;
        room
    };

    // Refusing a report keeps the invitation. Refusing the decline after accepting
    // the report leaves only the ordinary decline to do.
    let room = invite("Unwanted", &mut rooms).await;
    let reject = proxy
        .add(&serde_json::json!({
            "action":"answer", "method":"POST", "path":"/report$", "status":403,
            "json":{"errcode":"M_FORBIDDEN","error":"not accepted"}
        }))
        .await;
    assert!(ann.report_and_decline(&room, "refused").await.is_err());
    proxy.remove(reject).await;
    let requests = proxy.log(&posts).await;
    assert_eq!(requests.len(), 1);
    assert!(requests[0].path.ends_with("/report"));
    let refuse_leave = proxy
        .add(&serde_json::json!({
            "action":"answer", "method":"POST", "path":"/leave$", "status":403,
            "json":{"errcode":"M_FORBIDDEN","error":"leave refused"}
        }))
        .await;
    assert!(!ann.report_and_decline(&room, "  unwanted  ").await.unwrap());
    proxy.remove(refuse_leave).await;
    let requests = proxy.log(&posts).await;
    assert_eq!(requests.len(), 3);
    assert!(requests[1].path.ends_with("/report"));
    let body: serde_json::Value =
        serde_json::from_str(requests[1].body.as_deref().unwrap()).unwrap();
    assert_eq!(body["reason"], "unwanted");
    assert!(requests[2].path.ends_with("/leave"));
    assert_eq!(
        find(&rooms.borrow(), &room).unwrap().membership,
        Membership::Invited
    );
    ann.leave_room(&room).await.unwrap();
    wait_for(&mut rooms, "the declined invitation gone", |list| {
        find(list, &room).is_none().then_some(())
    })
    .await;

    // Accept while the answer to the report is still on its way.
    let room = invite("Accepted meanwhile", &mut rooms).await;
    let hold = proxy
        .add(&serde_json::json!({"action":"hold","method":"POST","path":"/report$"}))
        .await;
    let before = proxy.log(&posts).await.len();
    let (declined, ()) = tokio::join!(ann.report_and_decline(&room, "late"), async {
        proxy
            .wait_for("report accepted", &posts, |entries| {
                entries
                    .iter()
                    .any(|e| e.rule == Some(hold) && e.state == "held")
                    .then_some(())
            })
            .await;
        ann.join_room(&room).await.unwrap();
        proxy.remove(hold).await;
    });
    assert!(!declined.unwrap());
    assert!(matches!(
        ann.report_and_decline(&room, "stale").await,
        Err(Error::InvitationClosed)
    ));
    assert_eq!(proxy.log(&posts).await.len(), before + 1);
    assert!(!ann.standing(&room, sender.as_str()).await.unwrap().ignored);

    // A report with no reason also works, and leaves just this invitation.
    let room = invite("Another room", &mut rooms).await;
    let before = proxy.log(&posts).await.len();
    assert!(ann.report_and_decline(&room, "").await.unwrap());
    let sent = proxy.log(&posts).await;
    assert_eq!(sent.len(), before + 2);
    assert!(sent[before].path.ends_with("/report"));
    assert!(sent[before + 1].path.ends_with("/leave"));
    wait_for(&mut rooms, "the declined invitation gone", |list| {
        find(list, &room).is_none().then_some(())
    })
    .await;
}

/// Someone and a whole room are reported to those who run the server; an invitation is
/// declined and who sent it ignored at once.
#[tokio::test(flavor = "multi_thread")]
async fn reporting_and_declining_with_ignoring() {
    let Some(lab) = lab_url() else { return };
    let dir = tempfile::tempdir().unwrap();
    let store = StoreConfig {
        base: dir.path().to_str().unwrap().to_owned(),
        key: None,
    };
    let run = common::run();
    let (iris_name, jory_name) = (format!("iris{run}"), format!("jory{run}"));
    let iris_id = register(&lab, &iris_name, "iris-secret-1").await;
    let jory_id = register(&lab, &jory_name, "jory-secret-1").await;
    let (iris, _iris_sub, mut iris_rooms) =
        syncing(&store, &lab, &iris_name, "iris-secret-1").await;
    let (jory, _jory_sub, _jory_rooms) = syncing(&store, &lab, &jory_name, "jory-secret-1").await;

    let room = jory
        .create_room(Some("Loud"), &[iris_id.to_string()], true, None)
        .await
        .unwrap();
    wait_for(&mut iris_rooms, "the first invitation", |rooms| {
        find(rooms, &room).map(|_| ())
    })
    .await;
    iris.join_room(&room).await.unwrap();
    iris.report_room(&room, "nothing but noise").await.unwrap();
    // Both lab servers take reports of people (Matrix 1.14).
    assert!(
        iris.report_person(jory_id.as_str(), "shouts at everyone")
            .await
            .unwrap()
    );

    // A second invitation from him: declined, and he is ignored from then on.
    let again = jory
        .create_room(Some("Louder"), &[iris_id.to_string()], true, None)
        .await
        .unwrap();
    wait_for(&mut iris_rooms, "the second invitation", |rooms| {
        find(rooms, &again)
            .filter(|r| r.membership == Membership::Invited)
            .map(|_| ())
    })
    .await;
    iris.decline_and_ignore(&again).await.unwrap();
    wait_for(&mut iris_rooms, "the invitation gone", |rooms| {
        find(rooms, &again).is_none().then_some(())
    })
    .await;
    assert!(
        iris.standing(&room, jory_id.as_str())
            .await
            .unwrap()
            .ignored
    );
}

/// A space is a group of rooms: the list says which of the user's rooms is one, and the
/// server tells what it holds, joined or not.
#[tokio::test(flavor = "multi_thread")]
async fn a_space_tells_its_rooms() {
    let Some(lab) = lab_url() else { return };
    let dir = tempfile::tempdir().unwrap();
    let store = StoreConfig {
        base: dir.path().to_str().unwrap().to_owned(),
        key: None,
    };
    let run = common::run();
    let (wilma_name, xena_name) = (format!("wilma{run}"), format!("xenia{run}"));
    let wilma_id = register(&lab, &wilma_name, "wilma-secret-1").await;
    register(&lab, &xena_name, "xenia-secret-1").await;
    let token = api_login(&lab, &wilma_name, "wilma-secret-1").await;
    let wheel = api_create_public_room(&lab, &token, "Wheel room", &format!("wheel-{run}")).await;
    let glaze = api_create_public_room(&lab, &token, "Glaze room", &format!("glaze-{run}")).await;
    let space = api_create_space(
        &lab,
        &token,
        "Studio",
        &format!("studio-{run}"),
        &[&wheel, &glaze],
        wilma_id.server_name().as_str(),
    )
    .await;
    let server = wilma_id.server_name();
    let (xenia, _sub, mut rooms) = syncing(&store, &lab, &xena_name, "xenia-secret-1").await;

    // Joined, the space is in the list as a space, and its room as a room.
    assert_eq!(
        xenia
            .join(&format!("#studio-{run}:{server}"))
            .await
            .unwrap(),
        space
    );
    xenia.join(&wheel).await.unwrap();
    wait_for(&mut rooms, "the space and the room in the list", |list| {
        (find(list, &space)?.is_space && !find(list, &wheel)?.is_space).then_some(())
    })
    .await;

    // What it holds: both rooms, one joined and one not, and not the space itself.
    let mut held = xenia.space_rooms(&space).await.unwrap();
    held.sort_by(|a, b| a.name.cmp(&b.name));
    let told: Vec<_> = held
        .iter()
        .map(|room| (room.id.as_str(), room.name.as_deref(), room.joined))
        .collect();
    assert_eq!(
        told,
        [
            (glaze.as_str(), Some("Glaze room"), false),
            (wheel.as_str(), Some("Wheel room"), true)
        ]
    );
}

/// A space made here, and a room made in it: the space holds the room, and its members
/// may join the room without being invited; nobody else may. Only who runs the space may
/// put rooms in it.
#[tokio::test(flavor = "multi_thread")]
async fn a_space_made_here_holds_a_room_its_members_may_join() {
    let Some(lab) = lab_url() else { return };
    let dir = tempfile::tempdir().unwrap();
    let store = StoreConfig {
        base: dir.path().to_str().unwrap().to_owned(),
        key: None,
    };
    let run = common::run();
    let (abe_name, bea_name, cy_name) =
        (format!("abe{run}"), format!("bea{run}"), format!("cy{run}"));
    register(&lab, &abe_name, "abe-secret-1").await;
    let bea_id = register(&lab, &bea_name, "bea-secret-1").await;
    register(&lab, &cy_name, "cy-secret-1").await;
    let (abe, _abe_sub, mut abe_rooms) = syncing(&store, &lab, &abe_name, "abe-secret-1").await;

    let space = abe
        .create_space("Pottery club", &[bea_id.to_string()])
        .await
        .unwrap();
    wait_for(
        &mut abe_rooms,
        "the new space in the list, as a space",
        |list| find(list, &space)?.is_space.then_some(()),
    )
    .await;
    assert_eq!(abe.spaces_to_add_to().await, std::slice::from_ref(&space));
    let wheel = abe
        .create_room(Some("Wheel"), &[], true, Some(&space))
        .await
        .unwrap();
    let held = abe.space_rooms(&space).await.unwrap();
    assert_eq!(
        held.iter()
            .map(|room| (room.id.as_str(), room.joined))
            .collect::<Vec<_>>(),
        [(wheel.as_str(), true)]
    );

    // Bea, invited to the space, finds the room in it and joins it, uninvited.
    let (bea, _bea_sub, mut bea_rooms) = syncing(&store, &lab, &bea_name, "bea-secret-1").await;
    wait_for(&mut bea_rooms, "the invitation to the space", |list| {
        find(list, &space).map(|_| ())
    })
    .await;
    bea.join(&space).await.unwrap();
    let offered = bea.space_rooms(&space).await.unwrap();
    assert_eq!(
        offered
            .iter()
            .map(|room| (room.id.as_str(), room.joined))
            .collect::<Vec<_>>(),
        [(wheel.as_str(), false)]
    );
    assert_eq!(bea.join(&wheel).await.unwrap(), wheel);
    // She does not run the space: it is not hers to put rooms in.
    assert_eq!(bea.spaces_to_add_to().await, Vec::<String>::new());

    // Cy, who is not in the space, may not join the room.
    let (cy, _cy_sub, _cy_rooms) = syncing(&store, &lab, &cy_name, "cy-secret-1").await;
    assert!(cy.join(&wheel).await.is_err());
}

/// The settings of a room once they satisfy `check`, as this device has them after sync
/// (a room made elsewhere is not known here at once).
async fn settings_once(
    app: &App,
    room: &str,
    what: &str,
    check: impl Fn(&smaltino_core::RoomSettings) -> bool,
) -> smaltino_core::RoomSettings {
    let started = std::time::Instant::now();
    loop {
        let now = app.room_settings(room).await;
        if let Ok(now) = &now
            && check(now)
        {
            return now.clone();
        }
        assert!(started.elapsed() < TIMEOUT, "{what}: still {now:?}");
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

/// A room's state of one kind, as the server has it, over the plain API.
async fn api_state(lab: &str, token: &str, room: &str, kind: &str, key: &str) -> serde_json::Value {
    reqwest::Client::new()
        .get(format!(
            "{lab}/_matrix/client/v3/rooms/{room}/state/{kind}/{key}"
        ))
        .bearer_auth(token)
        .send()
        .await
        .expect("lab server reachable")
        .error_for_status()
        .expect("the state there")
        .json()
        .await
        .expect("a JSON response")
}

/// A room made in a space lets the space's members in, as its settings say, naming the
/// space. Set to let them in and have anyone else ask (`knock_restricted`), for the same
/// space: a member of the space joins it uninvited, and one who is not cannot join, but
/// asks; set back, it lets the members in as before. A room in no space is offered neither
/// rule, until a space lists it among its rooms; a room of version 9 is offered the
/// members of a space, but not asking as well (that takes version 10).
#[tokio::test(flavor = "multi_thread")]
#[allow(clippy::too_many_lines)] // one story, told in order
async fn a_room_in_a_space_lets_its_members_in_and_has_others_ask() {
    use Joining::{Anyone, Asking, AskingOrSpaceMembers, Invited, SpaceMembers};
    use serde_json::json;
    let Some(lab) = lab_url() else { return };
    let dir = tempfile::tempdir().unwrap();
    let store = StoreConfig {
        base: dir.path().to_str().unwrap().to_owned(),
        key: None,
    };
    let run = common::run();
    let (jop_name, kaat_name, rixt_name) = (
        format!("jop{run}"),
        format!("kaat{run}"),
        format!("rixt{run}"),
    );
    let jop_id = register(&lab, &jop_name, "jop-secret-1").await;
    let kaat_id = register(&lab, &kaat_name, "kaat-secret-1").await;
    let rixt_id = register(&lab, &rixt_name, "rixt-secret-1").await;
    let (jop, _jop_sub, mut jop_rooms) = syncing(&store, &lab, &jop_name, "jop-secret-1").await;
    let jop_token = token(&jop);
    let server = jop_id.server_name().to_string();

    let space = jop
        .create_space("Glaze club", &[kaat_id.to_string()])
        .await
        .unwrap();
    wait_for(&mut jop_rooms, "the new space, as a space", |list| {
        find(list, &space)?.is_space.then_some(())
    })
    .await;
    let kiln = jop
        .create_room(Some("Kiln"), &[], false, Some(&space))
        .await
        .unwrap();

    // As it was made: the space's members may join, the space named; both rules offered.
    let made = settings_once(&jop, &kiln, "a room for the space's members", |now| {
        now.joining == SpaceMembers
    })
    .await;
    assert_eq!(made.joining_space.as_deref(), Some("Glaze club"));
    assert_eq!(
        made.joining_choices,
        [Invited, Anyone, Asking, SpaceMembers, AskingOrSpaceMembers]
    );

    // Its members, or anyone who asks: for the same space, at the server too.
    jop.set_joining(&kiln, AskingOrSpaceMembers).await.unwrap();
    let asking = jop.room_settings(&kiln).await.unwrap();
    assert_eq!(
        (asking.joining, asking.joining_space.as_deref()),
        (AskingOrSpaceMembers, Some("Glaze club"))
    );
    let allow = json!([{ "type": "m.room_membership", "room_id": space }]);
    assert_eq!(
        api_state(&lab, &jop_token, &kiln, "m.room.join_rules", "").await,
        json!({ "join_rule": "knock_restricted", "allow": allow })
    );

    // Kaat, in the space, joins the room uninvited.
    let (kaat, _kaat_sub, mut kaat_rooms) =
        syncing(&store, &lab, &kaat_name, "kaat-secret-1").await;
    wait_for(&mut kaat_rooms, "the invitation to the space", |list| {
        find(list, &space).map(|_| ())
    })
    .await;
    kaat.join(&space).await.unwrap();
    assert_eq!(kaat.join(&kiln).await.unwrap(), kiln);

    // Rixt, who is not, cannot join it; she asks, and Jop sees her asking.
    let (rixt, _rixt_sub, mut rixt_rooms) =
        syncing(&store, &lab, &rixt_name, "rixt-secret-1").await;
    assert!(rixt.join(&kiln).await.is_err());
    let (on_requests, mut requests) = channel::<Vec<smaltino_core::JoinRequest>>();
    let _watching = jop.subscribe_join_requests(&kiln, on_requests).unwrap();
    assert_eq!(rixt.knock(&kiln, None).await.unwrap(), kiln);
    wait_for(
        &mut rixt_rooms,
        "the room asked to join, at rixt",
        |rooms| {
            find(rooms, &kiln)
                .filter(|room| room.membership == Membership::Knocked)
                .map(|_| ())
        },
    )
    .await;
    wait_for(&mut requests, "rixt's request at jop", |now| {
        now.iter()
            .find(|request| request.user_id == rixt_id.as_str())
            .map(|_| ())
    })
    .await;

    // And back: the members of the same space, without asking.
    jop.set_joining(&kiln, SpaceMembers).await.unwrap();
    assert_eq!(
        jop.room_settings(&kiln).await.unwrap().joining,
        SpaceMembers
    );
    assert_eq!(
        api_state(&lab, &jop_token, &kiln, "m.room.join_rules", "").await,
        json!({ "join_rule": "restricted", "allow": allow })
    );

    // A room in no space: neither rule, and neither can be set.
    let wheel = jop
        .create_room(Some("Wheel"), &[], false, None)
        .await
        .unwrap();
    let alone = jop.room_settings(&wheel).await.unwrap();
    assert_eq!(
        (alone.joining, alone.joining_space, alone.joining_choices),
        (Invited, None, vec![Invited, Anyone, Asking])
    );
    assert!(jop.set_joining(&wheel, SpaceMembers).await.is_err());
    assert!(jop.set_joining(&wheel, AskingOrSpaceMembers).await.is_err());
    // Until the space lists it among its rooms: then both, for that space.
    reqwest::Client::new()
        .put(format!(
            "{lab}/_matrix/client/v3/rooms/{space}/state/m.space.child/{wheel}"
        ))
        .bearer_auth(&jop_token)
        .json(&json!({ "via": [server] }))
        .send()
        .await
        .expect("lab server reachable")
        .error_for_status()
        .expect("the room listed in the space");
    let listed = settings_once(&jop, &wheel, "the space offered", |now| {
        now.joining_choices.contains(&AskingOrSpaceMembers)
    })
    .await;
    assert_eq!(listed.joining_space.as_deref(), Some("Glaze club"));
    jop.set_joining(&wheel, SpaceMembers).await.unwrap();
    assert_eq!(
        api_state(&lab, &jop_token, &wheel, "m.room.join_rules", "").await,
        json!({ "join_rule": "restricted", "allow": allow })
    );

    // A room of version 9 in the space: its members, but not asking as well.
    let made: serde_json::Value = reqwest::Client::new()
        .post(format!("{lab}/_matrix/client/v3/createRoom"))
        .bearer_auth(&jop_token)
        .json(&json!({
            "name": "Old shed", "preset": "private_chat", "room_version": "9",
            "initial_state": [{
                "type": "m.space.parent", "state_key": space,
                "content": { "via": [server], "canonical": true },
            }],
        }))
        .send()
        .await
        .expect("lab server reachable")
        .error_for_status()
        .expect("a room of version 9")
        .json()
        .await
        .expect("a JSON response");
    let shed = made["room_id"].as_str().expect("a room ID").to_owned();
    let old = settings_once(&jop, &shed, "the old room, in the space", |now| {
        now.version.as_deref() == Some("9") && now.joining_space.is_some()
    })
    .await;
    assert_eq!(old.joining_space.as_deref(), Some("Glaze club"));
    assert_eq!(old.joining_choices, [Invited, Anyone, Asking, SpaceMembers]);
    assert!(
        jop.set_joining(&shed, AskingOrSpaceMembers).await.is_err(),
        "no asking as well in a room of version 9"
    );
    jop.set_joining(&shed, SpaceMembers).await.unwrap();
    assert_eq!(
        jop.room_settings(&shed).await.unwrap().joining,
        SpaceMembers
    );
}

/// A room taken out of a space leaves no "Unsupported message" behind, in the room or in
/// the space. Clients and bridges take such a link away with an `m.space.parent` (in the
/// room) or `m.space.child` (in the space) without content, which the SDK cannot read
/// (matrix-org/matrix-rust-sdk#7532): it stands in the timeline as the link did, a change
/// of the room's state that the apps do not draw.
#[tokio::test(flavor = "multi_thread")]
async fn a_link_to_a_space_taken_away_is_no_unsupported_message() {
    let Some(lab) = lab_url() else { return };
    let dir = tempfile::tempdir().unwrap();
    let store = StoreConfig {
        base: dir.path().to_str().unwrap().to_owned(),
        key: None,
    };
    let run = common::run();
    let dora_name = format!("dora{run}");
    let dora_id = register(&lab, &dora_name, "dora-secret-1").await;
    let (dora, _dora_sub, _dora_rooms) = syncing(&store, &lab, &dora_name, "dora-secret-1").await;
    let space = dora.create_space("Studio", &[]).await.unwrap();
    let room = dora
        .create_room(Some("Wheel"), &[], false, None)
        .await
        .unwrap();
    let (on_room, room_items) = channel::<Vec<TimelineItem>>();
    let room_timeline = dora.open_timeline(&room, on_room).await.unwrap();
    let (on_space, space_items) = channel::<Vec<TimelineItem>>();
    let space_timeline = dora.open_timeline(&space, on_space).await.unwrap();

    // Each link put in place and taken away again over the plain API, as another client
    // does: with the servers to join through, then without any content.
    let server = dora_id.server_name().to_string();
    let link = |at: &str, kind: &str, key: &str, content: serde_json::Value| {
        let url = format!("{lab}/_matrix/client/v3/rooms/{at}/state/{kind}/{key}");
        let token = token(&dora);
        async move {
            let answer: serde_json::Value = reqwest::Client::new()
                .put(url)
                .bearer_auth(token)
                .json(&content)
                .send()
                .await
                .expect("lab server reachable")
                .error_for_status()
                .expect("the link sent")
                .json()
                .await
                .expect("a JSON response");
            answer["event_id"].as_str().expect("an event ID").to_owned()
        }
    };
    let state = |event_type: &str| EventBody::State {
        event_type: event_type.to_owned(),
    };
    let via = serde_json::json!({ "via": [server] });
    let parent = link(&room, "m.space.parent", &space, via.clone()).await;
    let put = body_in(&room_timeline, &room_items, &parent).await;
    assert_eq!(put, state("m.space.parent"));
    let child = link(&space, "m.space.child", &room, via).await;
    let put = body_in(&space_timeline, &space_items, &child).await;
    assert_eq!(put, state("m.space.child"));

    let no_parent = link(&room, "m.space.parent", &space, serde_json::json!({})).await;
    let no_child = link(&space, "m.space.child", &room, serde_json::json!({})).await;
    let taken = body_in(&room_timeline, &room_items, &no_parent).await;
    assert_eq!(taken, state("m.space.parent"), "the link taken away");
    let taken = body_in(&space_timeline, &space_items, &no_child).await;
    assert_eq!(taken, state("m.space.child"), "the link taken away");
    for (place, items) in [("room", &room_items), ("space", &space_items)] {
        let items = items.borrow();
        let unsupported: Vec<_> = items
            .iter()
            .filter(|item| {
                matches!(
                    item,
                    TimelineItem::Event {
                        body: EventBody::Unsupported { .. },
                        ..
                    }
                )
            })
            .collect();
        assert!(unsupported.is_empty(), "in the {place}: {unsupported:?}");
    }
}

/// What the event `event_id` says in a timeline, once it is there. It is looked for as a
/// view does: going back where the SDK let go of what came before (a sync answer that
/// brought only the latest of what came, as one can on a busy machine, leaves only that).
async fn body_in(
    timeline: &TimelineHandle,
    items: &watch::Receiver<Vec<TimelineItem>>,
    event_id: &str,
) -> EventBody {
    let body = |items: &[TimelineItem]| {
        items.iter().find_map(|item| match item {
            TimelineItem::Event {
                event_id: Some(id),
                body,
                ..
            } if id == event_id => Some(body.clone()),
            _ => None,
        })
    };
    let found = paginate_until(timeline, items, |items| body(items).is_some()).await;
    assert!(found, "{event_id} never came: {:?}", items.borrow());
    body(&items.borrow()).unwrap()
}

/// The poll among these items, if it is there: its item's ID and what it says.
fn poll_in(items: &[TimelineItem]) -> Option<(String, Vec<smaltino_core::PollAnswer>, bool, bool)> {
    items.iter().find_map(|item| match item {
        TimelineItem::Event {
            id,
            body:
                EventBody::Poll {
                    answers,
                    shows_votes,
                    ended,
                    ..
                },
            ..
        } => Some((id.clone(), answers.clone(), *shows_votes, *ended)),
        _ => None,
    })
}

/// A poll goes on when somebody else in the room says that it has ended, and ends when one who
/// may delete what others send says so: in the conversation and in the list of the room's polls.
#[tokio::test(flavor = "multi_thread")]
async fn a_poll_is_ended_only_by_who_may_end_it() {
    let Some(lab) = lab_url() else { return };
    let dir = tempfile::tempdir().unwrap();
    let store = StoreConfig {
        base: dir.path().to_str().unwrap().to_owned(),
        key: None,
    };
    let run = common::run();
    let names = ["pollmaker", "pollasker", "pollother"].map(|name| format!("{name}{run}"));
    let mut ids = Vec::new();
    for name in &names {
        ids.push(register(&lab, name, "poll-secret-1").await.to_string());
    }
    let (maker, _maker_sub, _maker_rooms) = syncing(&store, &lab, &names[0], "poll-secret-1").await;
    let (asker, _asker_sub, mut asker_rooms) =
        syncing(&store, &lab, &names[1], "poll-secret-1").await;
    let (other, _other_sub, mut other_rooms) =
        syncing(&store, &lab, &names[2], "poll-secret-1").await;
    let room = maker
        .create_room(Some("Which clay"), &ids[1..], false, None)
        .await
        .unwrap();
    for (app, rooms) in [(&asker, &mut asker_rooms), (&other, &mut other_rooms)] {
        wait_for(rooms, "the invitation", |all| find(all, &room).map(|_| ())).await;
        app.join_room(&room).await.unwrap();
    }
    let (on_items, mut items) = channel::<Vec<TimelineItem>>();
    let timeline = asker.open_timeline(&room, on_items).await.unwrap();
    let clays = ["Stoneware".to_owned(), "Porcelain".to_owned()];
    timeline
        .send_poll("Which clay?", &clays, false, false)
        .await
        .unwrap();
    let poll = wait_for(&mut items, "the poll on the server", |items| {
        items.iter().find_map(|item| match item {
            TimelineItem::Event {
                event_id: Some(id),
                body: EventBody::Poll { .. },
                ..
            } => Some(id.clone()),
            _ => None,
        })
    })
    .await;
    let ended = |items: &[TimelineItem]| poll_in(items).map(|(.., ended)| ended);
    let end = async |by: &App| {
        let room_id = matrix_sdk::ruma::RoomId::parse(&room).unwrap();
        let content = serde_json::json!({
            "m.relates_to": { "rel_type": "m.reference", "event_id": poll },
            "org.matrix.msc3381.poll.end": {},
            "org.matrix.msc1767.text": "The poll has ended.",
        });
        let there = by.client().get_room(&room_id).unwrap();
        there
            .send_raw("org.matrix.msc3381.poll.end", content)
            .await
            .unwrap();
        there
            .send_raw(
                "m.room.message",
                serde_json::json!({ "msgtype": "m.text", "body": format!("so says {}", by.user_id()) }),
            )
            .await
            .unwrap();
    };

    end(&other).await;
    wait_for(&mut items, "what the other said after it", |items| {
        has_text(items, &format!("so says {}", other.user_id()))
    })
    .await;
    assert_eq!(ended(&items.borrow()), Some(false), "ended by anyone");
    let listed = asker.room_polls(&room, None).await.unwrap().polls;
    assert_eq!(listed.len(), 1);
    assert!(!listed[0].ended, "ended by anyone, in the list");

    end(&maker).await;
    wait_for(&mut items, "the poll ended by who keeps order", |items| {
        (ended(items) == Some(true)).then_some(())
    })
    .await;
    let listed = asker.room_polls(&room, None).await.unwrap().polls;
    assert!(listed[0].ended, "in the list too");
}

/// A poll is asked with a command, shows its answers to everyone, counts each person's
/// latest vote, and takes no more once it has ended.
#[tokio::test(flavor = "multi_thread")]
#[allow(clippy::too_many_lines)] // one story, told in order
async fn a_poll_is_asked_voted_in_and_ended() {
    let Some(lab) = lab_url() else { return };
    let dir = tempfile::tempdir().unwrap();
    let store = StoreConfig {
        base: dir.path().to_str().unwrap().to_owned(),
        key: None,
    };
    let run = common::run();
    let (wout_name, ymke_name) = (format!("wout{run}"), format!("ymke{run}"));
    let wout_id = register(&lab, &wout_name, "wout-secret-1").await;
    let ymke_id = register(&lab, &ymke_name, "ymke-secret-1").await;
    let (wout, _wout_sub, _wout_rooms) = syncing(&store, &lab, &wout_name, "wout-secret-1").await;
    let (ymke, _ymke_sub, mut ymke_rooms) =
        syncing(&store, &lab, &ymke_name, "ymke-secret-1").await;
    let room = wout
        .create_room(Some("Kiln day"), &[ymke_id.to_string()], true, None)
        .await
        .unwrap();
    wait_for(&mut ymke_rooms, "ymke's invitation", |rooms| {
        find(rooms, &room).map(|_| ())
    })
    .await;
    ymke.join_room(&room).await.unwrap();
    wait_until_known(&wout, &ymke).await;

    let (on_wout, mut wout_items) = channel::<Vec<TimelineItem>>();
    let wout_timeline = wout.open_timeline(&room, on_wout).await.unwrap();
    let (on_ymke, mut ymke_items) = channel::<Vec<TimelineItem>>();
    let ymke_timeline = ymke.open_timeline(&room, on_ymke).await.unwrap();

    // A poll needs a question and at least two answers.
    assert!(matches!(
        wout.run_command(&room, "/poll Which day? | Friday").await,
        Err(smaltino_core::Error::CommandNeeds(..))
    ));
    let asked = wout
        .run_command(&room, "/poll Which day? | Friday | Saturday")
        .await
        .unwrap();
    assert!(asked.done);

    let (at_ymke, answers, shows_votes, ended) =
        wait_for(&mut ymke_items, "the poll at ymke", |items| poll_in(items)).await;
    assert_eq!(
        answers.iter().map(|a| a.text.as_str()).collect::<Vec<_>>(),
        ["Friday", "Saturday"]
    );
    assert!(shows_votes && !ended);
    assert!(answers.iter().all(|a| a.voters.is_empty()));

    // Yara votes, and then thinks again: only her latest choice counts.
    ymke_timeline
        .vote(&at_ymke, vec![answers[0].id.clone()])
        .await
        .unwrap();
    wait_for(&mut wout_items, "ymke's vote at wout", |items| {
        let (_, answers, ..) = poll_in(items)?;
        (answers[0].voters == [ymke_id.to_string()]).then_some(())
    })
    .await;
    ymke_timeline
        .vote(&at_ymke, vec![answers[1].id.clone()])
        .await
        .unwrap();
    let at_wout = wait_for(&mut wout_items, "ymke's second thought at wout", |items| {
        let (id, answers, ..) = poll_in(items)?;
        (answers[0].voters.is_empty() && answers[1].voters == [ymke_id.to_string()]).then_some(id)
    })
    .await;

    wout_timeline.end_poll(&at_wout).await.unwrap();
    wait_for(&mut ymke_items, "the end of the poll at ymke", |items| {
        let (_, answers, shows_votes, ended) = poll_in(items)?;
        (ended && shows_votes && answers[1].voters.len() == 1).then_some(())
    })
    .await;

    // One asked from the screen for it: several answers may be chosen, and who chose what
    // is kept until it has ended. Nothing to ask without two answers.
    assert!(matches!(
        wout_timeline
            .send_poll(
                "Which glazes?",
                &["celadon".to_owned(), " ".to_owned()],
                true,
                true
            )
            .await,
        Err(smaltino_core::Error::PollShape)
    ));
    let glazes = ["celadon", "tenmoku", "shino"].map(str::to_owned);
    wout_timeline
        .send_poll("Which glazes?", &glazes, true, true)
        .await
        .unwrap();
    wait_for(&mut ymke_items, "the second poll at ymke", |items| {
        items.iter().find_map(|item| match item {
            TimelineItem::Event {
                body:
                    EventBody::Poll {
                        question,
                        answers,
                        max_selections: 3,
                        shows_votes: false,
                        ended: false,
                    },
                ..
            } if question == "Which glazes?" && answers.len() == 3 => Some(()),
            _ => None,
        })
    })
    .await;

    // The room's polls, as its info lists them: latest first, who asked each, and whether it
    // has ended; what was said around them is not among them. Of this encrypted room this
    // device picks them out of what it decrypts.
    let listed = |polls: &smaltino_core::RoomPolls| {
        polls
            .polls
            .iter()
            .map(|p| (p.question.clone(), p.ended, p.sender.user_id.clone()))
            .collect::<Vec<_>>()
    };
    let wout_id = wout_id.to_string();
    let polls = polls_once_there(&ymke, &room, 2).await;
    assert_eq!(
        listed(&polls),
        [
            ("Which glazes?".to_owned(), false, wout_id.clone()),
            ("Which day?".to_owned(), true, wout_id.clone()),
        ]
    );
    assert!(polls.polls[0].timestamp >= polls.polls[1].timestamp);
    assert!(polls.polls.iter().all(|p| p.event_id.starts_with('$')));
    if let Some(more) = polls.more.as_deref() {
        assert_eq!(ymke.room_polls(&room, Some(more)).await.unwrap().polls, []);
    }
    // Of an unencrypted room the server picks them out.
    let plain = wout
        .create_room(Some("Tea break"), &[], false, None)
        .await
        .unwrap();
    wout.run_command(&plain, "/poll Tea or coffee? | Tea | Coffee")
        .await
        .unwrap();
    assert_eq!(
        listed(&polls_once_there(&wout, &plain, 1).await),
        [("Tea or coffee?".to_owned(), false, wout_id.clone())]
    );
}

/// The polls of a room once there are at least `count`: asked again for a few seconds, as
/// Synapse may leave what was just sent out of `/messages` for a moment (as for the files).
async fn polls_once_there(app: &App, room: &str, count: usize) -> smaltino_core::RoomPolls {
    let mut found = app.room_polls(room, None).await.unwrap();
    for _ in 0..50 {
        if found.polls.len() >= count {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        found = app.room_polls(room, None).await.unwrap();
    }
    found
}

/// A place sent in a message (MSC3488): where the sender is, with how far off that may be,
/// and a pin they placed, with words; each arrives as a place, encrypted as the room is.
/// What is no place on earth is not sent.
#[tokio::test(flavor = "multi_thread")]
async fn a_place_is_sent_and_arrives() {
    let Some(lab) = lab_url() else { return };
    let dir = tempfile::tempdir().unwrap();
    let store = StoreConfig {
        base: dir.path().to_str().unwrap().to_owned(),
        key: None,
    };
    let run = common::run();
    let (gijs_name, hanna_name) = (format!("gijs{run}"), format!("hanna{run}"));
    register(&lab, &gijs_name, "gijs-secret-1").await;
    let hanna_id = register(&lab, &hanna_name, "hanna-secret-1").await;
    let (gijs, _gijs_sub, _gijs_rooms) = syncing(&store, &lab, &gijs_name, "gijs-secret-1").await;
    let (hanna, _hanna_sub, mut hanna_rooms) =
        syncing(&store, &lab, &hanna_name, "hanna-secret-1").await;
    let room = gijs
        .create_room(Some("Kiln day"), &[hanna_id.to_string()], true, None)
        .await
        .unwrap();
    wait_for(&mut hanna_rooms, "hanna's invitation", |rooms| {
        find(rooms, &room).map(|_| ())
    })
    .await;
    hanna.join_room(&room).await.unwrap();
    wait_until_known(&gijs, &hanna).await;

    let (on_gijs, _gijs_items) = channel::<Vec<TimelineItem>>();
    let gijs_timeline = gijs.open_timeline(&room, on_gijs).await.unwrap();
    let (on_hanna, mut hanna_items) = channel::<Vec<TimelineItem>>();
    let _hanna_timeline = hanna.open_timeline(&room, on_hanna).await.unwrap();

    assert!(matches!(
        gijs_timeline
            .send_location(91.0, 4.9, None, None, true)
            .await,
        Err(smaltino_core::Error::NotAPlace)
    ));
    gijs_timeline
        .send_location(52.370_216, 4.895_168, Some(12.4), None, true)
        .await
        .unwrap();
    gijs_timeline
        .send_location(52.358_4, 4.881_1, None, Some("The kiln".to_owned()), false)
        .await
        .unwrap();

    let places = wait_for(&mut hanna_items, "both places at hanna", |items| {
        let places: Vec<_> = items
            .iter()
            .filter_map(|item| match item {
                TimelineItem::Event {
                    body:
                        EventBody::Location {
                            place: Some(place),
                            description,
                            sender_was_there,
                            ..
                        },
                    ..
                } => Some((*place, description.clone(), *sender_was_there)),
                _ => None,
            })
            .collect();
        (places.len() == 2).then_some(places)
    })
    .await;
    let (here, words, there) = &places[0];
    assert!((here.latitude - 52.370_216).abs() < 1e-6 && (here.longitude - 4.895_168).abs() < 1e-6);
    assert_eq!(here.uncertainty, Some(12.0));
    assert!(words.is_none() && *there);
    let (pin, words, there) = &places[1];
    assert!((pin.latitude - 52.358_4).abs() < 1e-6 && pin.uncertainty.is_none());
    assert_eq!(words.as_deref(), Some("The kiln"));
    assert!(!there);

    // In the list of rooms: what it is, in words.
    wait_for(&mut hanna_rooms, "the place in hanna's list", |rooms| {
        let latest = find(rooms, &room)?.latest.clone()?;
        (latest.text == "[Location] The kiln").then_some(())
    })
    .await;
}

/// A forwarded message among `items` that says something `like` takes: who sent it here,
/// and where it says it was first written.
fn forwarded(
    items: &[TimelineItem],
    like: impl Fn(&TimelineItem) -> bool,
) -> Option<(String, smaltino_core::ForwardedFrom)> {
    items.iter().find_map(|item| match item {
        TimelineItem::Event {
            sender,
            forwarded_from: Some(from),
            ..
        } if like(item) => Some((sender.clone(), from.clone())),
        _ => None,
    })
}

/// Invites `guest` into a new room of `host`'s, waits until they are in it and, in an
/// encrypted one, until `host` knows their device; returns the room's ID.
async fn room_of_two(
    host: &App,
    guest: &App,
    guest_rooms: &mut watch::Receiver<Vec<RoomSummary>>,
    name: &str,
    encrypted: bool,
) -> String {
    let room = host
        .create_room(Some(name), &[guest.user_id().to_owned()], encrypted, None)
        .await
        .unwrap();
    wait_for(guest_rooms, &format!("the invitation to {name}"), |rooms| {
        find(rooms, &room).map(|_| ())
    })
    .await;
    guest.join_room(&room).await.unwrap();
    if encrypted {
        wait_until_known(host, guest).await;
    }
    room
}

/// A message forwarded to another room says whose it was, in which room, which one and
/// when (MSC2723): in an encrypted room as in one that is not, a place as words are, and to
/// someone who shares no room with its writer, who has the name the forward brings along.
/// A link leads to it for whoever is in its room. Forwarded on again, it still names where
/// it was first written, not the room it came through.
#[tokio::test(flavor = "multi_thread")]
#[allow(clippy::too_many_lines)] // one story, told in order
async fn a_forwarded_message_says_where_it_was_first_written() {
    let Some(lab) = lab_url() else { return };
    let dir = tempfile::tempdir().unwrap();
    let store = StoreConfig {
        base: dir.path().to_str().unwrap().to_owned(),
        key: None,
    };
    let run = common::run();
    let (tessel_name, wouter_name, xandra_name) = (
        format!("tessel{run}"),
        format!("wouter{run}"),
        format!("xandra{run}"),
    );
    let tessel_id = register(&lab, &tessel_name, "tessel-secret-1").await;
    register(&lab, &wouter_name, "wouter-secret-1").await;
    register(&lab, &xandra_name, "xandra-secret-1").await;
    let (tessel, _tessel_sub, _tessel_rooms) =
        syncing(&store, &lab, &tessel_name, "tessel-secret-1").await;
    let (wouter, _wouter_sub, mut wouter_rooms) =
        syncing(&store, &lab, &wouter_name, "wouter-secret-1").await;
    let (xandra, _xandra_sub, mut xandra_rooms) =
        syncing(&store, &lab, &xandra_name, "xandra-secret-1").await;
    let tessel_shown = format!("Tessel {run}");
    tessel.set_display_name(&tessel_shown).await.unwrap();

    // Tessel and Wouter in the kiln, Wouter and Xandra in the shed (both encrypted);
    // Xandra and Wouter in the yard, which is not. Xandra shares no room with Tessel.
    let kiln = room_of_two(&tessel, &wouter, &mut wouter_rooms, "Kiln", true).await;
    let shed = room_of_two(&wouter, &xandra, &mut xandra_rooms, "Shed", true).await;
    let yard = room_of_two(&xandra, &wouter, &mut wouter_rooms, "Yard", false).await;

    let (on_items, mut tessel_items) = channel::<Vec<TimelineItem>>();
    let tessel_kiln = tessel.open_timeline(&kiln, on_items).await.unwrap();
    tessel_kiln.send_text("the glaze is ready").await.unwrap();
    tessel_kiln
        .send_location(52.358_4, 4.881_1, None, Some("The kiln".to_owned()), false)
        .await
        .unwrap();
    let said = |item: &TimelineItem| text_of(item) == Some("the glaze is ready");
    let place = |item: &TimelineItem| {
        matches!(
            item,
            TimelineItem::Event {
                body: EventBody::Location { description: Some(d), .. },
                ..
            } if d == "The kiln"
        )
    };
    // Tessel's message, not a forward itself; when it was written, as the server has it.
    let original = wait_for(&mut tessel_items, "tessel's message sent", |items| {
        items.iter().find_map(|item| match item {
            TimelineItem::Event {
                event_id: Some(id),
                forwarded_from: None,
                ..
            } if said(item) => Some(id.clone()),
            _ => None,
        })
    })
    .await;
    let written = reqwest::Client::new()
        .get(format!(
            "{lab}/_matrix/client/v3/rooms/{kiln}/event/{original}"
        ))
        .bearer_auth(token(&tessel))
        .send()
        .await
        .expect("lab server reachable")
        .json::<serde_json::Value>()
        .await
        .unwrap()["origin_server_ts"]
        .as_u64()
        .expect("the time the server has");

    // Wouter forwards both to the shed.
    let (on_items, mut wouter_items) = channel::<Vec<TimelineItem>>();
    let wouter_kiln = wouter.open_timeline(&kiln, on_items).await.unwrap();
    let ids = wait_for(
        &mut wouter_items,
        "tessel's message and place at wouter",
        |items| {
            let id = |like: &dyn Fn(&TimelineItem) -> bool| {
                items.iter().find_map(|item| match item {
                    TimelineItem::Event {
                        id,
                        actionable: true,
                        ..
                    } if like(item) => Some(id.clone()),
                    _ => None,
                })
            };
            Some((id(&said)?, id(&place)?))
        },
    )
    .await;
    wouter_kiln.forward(&ids.0, &shed).await.unwrap();
    wouter_kiln.forward(&ids.1, &shed).await.unwrap();

    // Xandra has it as Wouter's message, from Tessel in the kiln, with the name Wouter's app
    // gave along; she is not in the kiln, so nothing leads there.
    let (on_items, mut xandra_items) = channel::<Vec<TimelineItem>>();
    let xandra_shed = xandra.open_timeline(&shed, on_items).await.unwrap();
    let (by, from) = wait_for(&mut xandra_items, "the forward at xandra", |items| {
        forwarded(items, said)
    })
    .await;
    assert_eq!(by, wouter.user_id());
    assert_eq!(from.sender, tessel_id.as_str());
    assert_eq!(from.sender_name.as_deref(), Some(tessel_shown.as_str()));
    assert_eq!(from.room_id, kiln);
    assert_eq!(from.event_id.as_deref(), Some(original.as_str()));
    assert_eq!(from.timestamp, written);
    assert_eq!(from.link, None);
    let (by, from) = wait_for(
        &mut xandra_items,
        "the forwarded place at xandra",
        |items| forwarded(items, place),
    )
    .await;
    assert_eq!(
        (by.as_str(), from.sender.as_str()),
        (wouter.user_id(), tessel_id.as_str())
    );
    assert_eq!(from.room_id, kiln);

    // Wouter is in the kiln: the link leads to Tessel's message there.
    let (on_items, mut wouter_shed_items) = channel::<Vec<TimelineItem>>();
    let _wouter_shed = wouter.open_timeline(&shed, on_items).await.unwrap();
    let (_, from) = wait_for(&mut wouter_shed_items, "the forward at wouter", |items| {
        forwarded(items, said)
    })
    .await;
    let link = from
        .link
        .expect("a link to the original for one in its room");
    let target = wouter.link_target(&link).await.unwrap().unwrap();
    assert_eq!(target.room_id.as_deref(), Some(kiln.as_str()));
    assert_eq!(target.event_id.as_deref(), Some(original.as_str()));
    assert!(target.joined);

    // Xandra forwards the forward on to the yard: it still comes from Tessel in the kiln.
    let again = wait_for(&mut xandra_items, "the forward sent at xandra", |items| {
        items.iter().find_map(|item| match item {
            TimelineItem::Event {
                id,
                actionable: true,
                forwarded_from: Some(_),
                ..
            } if said(item) => Some(id.clone()),
            _ => None,
        })
    })
    .await;
    xandra_shed.forward(&again, &yard).await.unwrap();
    let (on_items, mut wouter_yard_items) = channel::<Vec<TimelineItem>>();
    let _wouter_yard = wouter.open_timeline(&yard, on_items).await.unwrap();
    let (by, from) = wait_for(
        &mut wouter_yard_items,
        "the forward of the forward at wouter",
        |items| forwarded(items, said),
    )
    .await;
    assert_eq!(by, xandra.user_id());
    assert_eq!(from.sender, tessel_id.as_str());
    assert_eq!(from.sender_name.as_deref(), Some(tessel_shown.as_str()));
    assert_eq!(from.room_id, kiln);
    assert_eq!(from.event_id.as_deref(), Some(original.as_str()));
    assert_eq!(from.timestamp, written);
    assert!(from.link.is_some());
}

/// The messages of `items` that are on the server and say `wanted`, as words or under a
/// file: how many there are.
fn on_server_saying(items: &[TimelineItem], wanted: &str) -> usize {
    items
        .iter()
        .filter(|item| match item {
            TimelineItem::Event {
                event_id: Some(_),
                body: EventBody::Text { text, .. } | EventBody::Media { text, .. },
                ..
            } => text == wanted,
            _ => false,
        })
        .count()
}

/// Words, a picture with words under it, and forwarded messages go to several rooms at once,
/// and each room says how it went, as it comes and at the end: an encrypted room and one that
/// is not have them, one the user has left says why not, and the others go on regardless.
/// Where the server refuses them for good (the user may not write there), the room says so
/// and what waits there; "Try again", once they may write, sends that once more, and it comes
/// once.
#[tokio::test(flavor = "multi_thread")]
#[allow(clippy::too_many_lines)] // one story, told in order
async fn sending_to_several_rooms_says_how_it_went_in_each() {
    use matrix_sdk::{RoomState, room::power_levels::RoomPowerLevelChanges};
    use smaltino_core::{NotSent, Outgoing, SentTo};

    let Some(lab) = lab_url() else { return };
    let dir = tempfile::tempdir().unwrap();
    let store = StoreConfig {
        base: dir.path().to_str().unwrap().to_owned(),
        key: None,
    };
    let run = common::run();
    let (pieke_name, quirijn_name) = (format!("pieke{run}"), format!("quirijn{run}"));
    register(&lab, &pieke_name, "pieke-secret-1").await;
    register(&lab, &quirijn_name, "quirijn-secret-1").await;
    let (pieke, _pieke_sub, mut pieke_rooms) =
        syncing(&store, &lab, &pieke_name, "pieke-secret-1").await;
    let (quirijn, _quirijn_sub, mut quirijn_rooms) =
        syncing(&store, &lab, &quirijn_name, "quirijn-secret-1").await;

    // The sealed room is encrypted, the open one is not, and Pieke left the gone one.
    let sealed = room_of_two(&pieke, &quirijn, &mut quirijn_rooms, "Sealed", true).await;
    let open = room_of_two(&pieke, &quirijn, &mut quirijn_rooms, "Open", false).await;
    let gone = room_of_two(&pieke, &quirijn, &mut quirijn_rooms, "Gone", false).await;
    pieke.leave_room(&gone).await.unwrap();
    let gone_id = <&matrix_sdk::ruma::RoomId>::try_from(gone.as_str()).unwrap();
    for _ in 0..100 {
        if pieke.client().get_room(gone_id).map(|r| r.state()) != Some(RoomState::Joined) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }

    let reads = |room: &str| {
        let (quirijn, room) = (&quirijn, room.to_owned());
        async move {
            let (on_items, items) = channel::<Vec<TimelineItem>>();
            let timeline = quirijn.open_timeline(&room, on_items).await.unwrap();
            (timeline, items)
        }
    };
    let (_sealed_read, mut sealed_items) = reads(&sealed).await;
    let (_open_read, mut open_items) = reads(&open).await;

    // Words to all three: two have them, the third says why not, and each is told.
    let words = format!("to all of you at once {run}");
    let (on_sent, told) = collecting::<SentTo>();
    let rooms = vec![sealed.clone(), open.clone(), gone.clone()];
    let sent = pieke
        .send_to_rooms(
            &rooms,
            &Outgoing {
                text: Some(words.clone()),
                file: None,
            },
            on_sent,
        )
        .await;
    eprintln!("words: {sent:?}");
    assert_eq!(
        sent.iter().map(|s| s.room_id.as_str()).collect::<Vec<_>>(),
        rooms.iter().map(String::as_str).collect::<Vec<_>>(),
        "one for each room, in the order asked"
    );
    assert!(sent[0].sent && sent[0].why.is_none(), "{sent:?}");
    assert!(sent[1].sent && sent[1].why.is_none(), "{sent:?}");
    assert!(!sent[2].sent, "{sent:?}");
    // Not allowed there, or left: said in plain words by each app; the core's own words for
    // the logs.
    assert_eq!(sent[2].why, Some(NotSent::NotAllowed), "{sent:?}");
    assert_eq!(
        sent[2].detail.as_deref(),
        Some("you are not in this room"),
        "{sent:?}"
    );
    assert!(sent[2].waiting.is_empty(), "nothing was queued: {sent:?}");
    let mut heard = told.borrow().clone();
    heard.sort_by(|a, b| a.room_id.cmp(&b.room_id));
    let mut all = sent.clone();
    all.sort_by(|a, b| a.room_id.cmp(&b.room_id));
    assert_eq!(heard, all, "each room told as it came");
    for (items, room) in [(&mut sealed_items, "sealed"), (&mut open_items, "open")] {
        wait_for(items, &format!("the words in the {room} room"), |items| {
            (on_server_saying(items, &words) == 1).then_some(())
        })
        .await;
    }

    // A picture, with the words that came with it under it, to the two rooms: encrypted in the
    // one, and read there.
    let under = format!("a picture for both {run}");
    let sent = pieke
        .send_to_rooms(
            &[sealed.clone(), open.clone()],
            &Outgoing {
                text: Some(under.clone()),
                file: Some(Attachment {
                    filename: "glass.png".to_owned(),
                    mime: "image/png".to_owned(),
                    bytes: PICTURE.to_vec(),
                    width: Some(64),
                    height: Some(48),
                    duration: None,
                    caption: None,
                    thumbnail: None,
                    voice: None,
                }),
            },
            Box::new(|_| {}),
        )
        .await;
    eprintln!("picture: {sent:?}");
    assert!(sent.iter().all(|s| s.sent), "{sent:?}");
    for (items, room) in [(&mut sealed_items, "sealed"), (&mut open_items, "open")] {
        wait_for(items, &format!("the picture in the {room} room"), |items| {
            items.iter().find_map(|item| match item {
                TimelineItem::Event {
                    event_id: Some(_),
                    body:
                        EventBody::Media {
                            media: MediaKind::Image,
                            text,
                            filename,
                            ..
                        },
                    ..
                } if *text == under && filename == "glass.png" => Some(()),
                _ => None,
            })
        })
        .await;
    }

    // Quirijn's hall, where only the moderators may write: the server refuses Pieke's words
    // for good, and the sealed room has them all the same.
    let hall = room_of_two(&quirijn, &pieke, &mut pieke_rooms, "Hall", false).await;
    let hall_room = quirijn
        .client()
        .get_room(<&matrix_sdk::ruma::RoomId>::try_from(hall.as_str()).unwrap())
        .unwrap();
    let mut only_moderators = RoomPowerLevelChanges::new();
    only_moderators.events_default = Some(50);
    hall_room
        .apply_power_level_changes(only_moderators)
        .await
        .unwrap();
    let (_hall_read, mut hall_items) = reads(&hall).await;
    let refused = format!("may I say this {run}");
    let sent = pieke
        .send_to_rooms(
            &[hall.clone(), sealed.clone()],
            &Outgoing {
                text: Some(refused.clone()),
                file: None,
            },
            Box::new(|_| {}),
        )
        .await;
    eprintln!("refused: {sent:?}");
    assert!(!sent[0].sent, "{sent:?}");
    assert_eq!(sent[0].why, Some(NotSent::NotAllowed), "{sent:?}");
    assert!(
        sent[0]
            .detail
            .as_deref()
            .is_some_and(|d| d.contains("M_FORBIDDEN")),
        "the server's refusal, for the logs: {sent:?}"
    );
    assert_eq!(
        sent[0].waiting.len(),
        1,
        "the refused message waits: {sent:?}"
    );
    assert!(sent[1].sent, "{sent:?}");
    wait_for(
        &mut sealed_items,
        "the refused words in the sealed room",
        |items| (on_server_saying(items, &refused) == 1).then_some(()),
    )
    .await;

    // Allowed to write, "Try again" sends what waits, once.
    let mut everyone = RoomPowerLevelChanges::new();
    everyone.events_default = Some(0);
    hall_room.apply_power_level_changes(everyone).await.unwrap();
    let again = pieke.send_again(&hall, &sent[0].waiting).await;
    eprintln!("again: {again:?}");
    assert!(again.sent, "{again:?}");
    assert!(again.waiting.is_empty(), "{again:?}");
    wait_for(&mut hall_items, "the words in the hall, once", |items| {
        (on_server_saying(items, &refused) == 1).then_some(())
    })
    .await;

    // Two messages of the sealed room forwarded to the open room and the hall, in order; the
    // gone room says why not.
    let (on_items, mut pieke_sealed_items) = channel::<Vec<TimelineItem>>();
    let pieke_sealed = pieke.open_timeline(&sealed, on_items).await.unwrap();
    let ids = wait_for(
        &mut pieke_sealed_items,
        "the words and the picture at pieke",
        |items| {
            let id = |wanted: &str| {
                items.iter().find_map(|item| match item {
                    TimelineItem::Event {
                        id,
                        actionable: true,
                        body: EventBody::Text { text, .. } | EventBody::Media { text, .. },
                        ..
                    } if text == wanted => Some(id.clone()),
                    _ => None,
                })
            };
            Some(vec![id(&words)?, id(&under)?])
        },
    )
    .await;
    let (on_sent, told) = collecting::<SentTo>();
    let sent = pieke_sealed
        .forward_to_rooms(&ids, &[open.clone(), hall.clone(), gone.clone()], on_sent)
        .await;
    eprintln!("forwarded: {sent:?}");
    assert!(sent[0].sent && sent[1].sent, "{sent:?}");
    assert!(!sent[2].sent && sent[2].waiting.is_empty(), "{sent:?}");
    assert_eq!(sent[2].why, Some(NotSent::NotAllowed), "{sent:?}");
    assert_eq!(told.borrow().len(), 3);
    for (items, room) in [(&mut open_items, "open"), (&mut hall_items, "hall")] {
        wait_for(
            items,
            &format!("the forwards in the {room} room"),
            |items| {
                let words_at = items.iter().position(|item| {
                    matches!(
                        item,
                        TimelineItem::Event {
                            forwarded_from: Some(_),
                            event_id: Some(_),
                            ..
                        }
                    ) && text_of(item) == Some(words.as_str())
                })?;
                let picture_at = items.iter().position(|item| {
                    matches!(
                        item,
                        TimelineItem::Event {
                            forwarded_from: Some(_),
                            event_id: Some(_),
                            body: EventBody::Media { text, .. },
                            ..
                        } if *text == under
                    )
                })?;
                (words_at < picture_at).then_some(())
            },
        )
        .await;
    }
}

/// One's place shared as it changes (live location): started for a while in a room anyone in
/// it may share in (as smaltino makes them), each new place arriving on the one item, stopped,
/// and over there; the device knows where it shares, to go on with it after a restart.
#[tokio::test(flavor = "multi_thread")]
#[allow(clippy::too_many_lines)] // one story, told in order
async fn a_place_is_shared_as_it_changes_and_then_stopped() {
    let Some(lab) = lab_url() else { return };
    let dir = tempfile::tempdir().unwrap();
    let store = StoreConfig {
        base: dir.path().to_str().unwrap().to_owned(),
        key: None,
    };
    let run = common::run();
    let (nel_name, oor_name) = (format!("nel{run}"), format!("oor{run}"));
    let nel_id = register(&lab, &nel_name, "nel-secret-1").await;
    register(&lab, &oor_name, "oor-secret-1").await;
    let (nel, _nel_sub, mut nel_rooms) = syncing(&store, &lab, &nel_name, "nel-secret-1").await;
    let (oor, _oor_sub, mut oor_rooms) = syncing(&store, &lab, &oor_name, "oor-secret-1").await;
    // Oor makes the room and Nel, who only joins it, shares: anyone in it may.
    let room = oor
        .create_room(Some("Walk to the kiln"), &[nel_id.to_string()], true, None)
        .await
        .unwrap();
    wait_for(&mut nel_rooms, "nel's invitation", |rooms| {
        find(rooms, &room).map(|_| ())
    })
    .await;
    nel.join_room(&room).await.unwrap();
    wait_until_known(&oor, &nel).await;
    let (on_oor, mut oor_items) = channel::<Vec<TimelineItem>>();
    let _oor_timeline = oor.open_timeline(&room, on_oor).await.unwrap();

    assert!(matches!(
        nel.start_sharing_location(&room, 0).await,
        Err(smaltino_core::Error::NotLongEnough)
    ));
    let before = now_ms();
    nel.start_sharing_location(&room, 15).await.unwrap();
    let shares = nel.sharing_location().await.unwrap();
    assert_eq!(shares.len(), 1, "{shares:?}");
    assert_eq!(shares[0].room_id, room);
    let quarter = 15 * 60 * 1000;
    assert!(
        (before + quarter - 5_000..=now_ms() + quarter + 5_000).contains(&shares[0].until),
        "{shares:?}"
    );
    let live = |items: &[TimelineItem]| {
        items.iter().rev().find_map(|item| match item {
            TimelineItem::Event {
                sender,
                body:
                    EventBody::LiveLocation {
                        place, live, until, ..
                    },
                ..
            } if *sender == nel_id.as_str() => Some((*place, *live, *until)),
            _ => None,
        })
    };
    // Before a place comes, the share is there without one.
    wait_for(
        &mut oor_items,
        "the share at oor, without a place",
        |items| {
            live(items)
                .filter(|(place, on, _)| place.is_none() && *on)
                .map(|_| ())
        },
    )
    .await;

    assert!(matches!(
        nel.share_location_now(&room, 91.0, 4.9, None).await,
        Err(smaltino_core::Error::NotAPlace)
    ));
    nel.share_location_now(&room, 52.370_2, 4.895_1, Some(10.0))
        .await
        .unwrap();
    wait_for(&mut oor_items, "the first place at oor", |items| {
        let (place, on, until) = live(items)?;
        let place = place?;
        assert_eq!(until, shares[0].until);
        (on && (place.latitude - 52.370_2).abs() < 1e-6).then_some(())
    })
    .await;
    nel.share_location_now(&room, 52.380_9, 4.902_7, None)
        .await
        .unwrap();
    wait_for(
        &mut oor_items,
        "the next place, on the same item",
        |items| {
            let items_shared: Vec<_> = items
                .iter()
                .filter(|item| {
                    matches!(
                        item,
                        TimelineItem::Event {
                            body: EventBody::LiveLocation { .. },
                            ..
                        }
                    )
                })
                .collect();
            let (place, _, _) = live(items)?;
            (items_shared.len() == 1 && (place?.latitude - 52.380_9).abs() < 1e-6).then_some(())
        },
    )
    .await;
    // In the room list: what it is, in words.
    wait_for(&mut oor_rooms, "the share in oor's list", |rooms| {
        let latest = find(rooms, &room)?.latest.clone()?;
        (latest.text == "[Live location]").then_some(())
    })
    .await;

    nel.stop_sharing_location(&room).await.unwrap();
    wait_for(&mut oor_items, "the share over at oor", |items| {
        live(items)
            .filter(|(place, on, _)| !on && place.is_some())
            .map(|_| ())
    })
    .await;
    // Stopped twice is stopped; no place goes with a share that is over.
    nel.stop_sharing_location(&room).await.unwrap();
    for _ in 0..100 {
        if nel.sharing_location().await.unwrap().is_empty() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert_eq!(nel.sharing_location().await.unwrap(), []);
    assert!(matches!(
        nel.share_location_now(&room, 52.0, 4.0, None).await,
        Err(smaltino_core::Error::NotSharingLocation(_))
    ));
}

/// A conversation exported from its start, oldest first, as the device reads it: what was
/// changed as it is now, marked so; an answer in a thread in its place, marked so; a place
/// as a place. And the same as JSON, with the room's name.
#[tokio::test(flavor = "multi_thread")]
#[allow(clippy::too_many_lines)] // one story, told in order
async fn a_conversation_is_exported_from_its_start() {
    let Some(lab) = lab_url() else { return };
    let dir = tempfile::tempdir().unwrap();
    let store = StoreConfig {
        base: dir.path().to_str().unwrap().to_owned(),
        key: None,
    };
    let run = common::run();
    let pip_name = format!("pip{run}");
    register(&lab, &pip_name, "pip-secret-1").await;
    let (pip, _pip_sub, _pip_rooms) = syncing(&store, &lab, &pip_name, "pip-secret-1").await;
    let room = pip
        .create_room(Some("Glaze notes"), &[], true, None)
        .await
        .unwrap();
    let (on_items, mut items) = channel::<Vec<TimelineItem>>();
    let timeline = pip.open_timeline(&room, on_items).await.unwrap();
    let mine = |items: &[TimelineItem], wanted: &str| {
        items.iter().find_map(|item| match item {
            TimelineItem::Event {
                id,
                event_id: Some(event_id),
                body: EventBody::Text { text, .. },
                ..
            } if text == wanted => Some((id.clone(), event_id.clone())),
            _ => None,
        })
    };
    timeline.send_text("first coat thin").await.unwrap();
    let (_, first) = wait_for(&mut items, "the first sent", |items| {
        mine(items, "first coat thin")
    })
    .await;
    timeline.send_text("second coat tick").await.unwrap();
    let (second, _) = wait_for(&mut items, "the second sent", |items| {
        mine(items, "second coat tick")
    })
    .await;
    timeline.edit(&second, "second coat thick").await.unwrap();
    wait_for(&mut items, "the second changed", |items| {
        mine(items, "second coat thick")
    })
    .await;
    let (on_thread, mut thread_items) = channel::<Vec<TimelineItem>>();
    let thread = pip.open_thread(&room, &first, on_thread).await.unwrap();
    thread.send_text("and let it dry").await.unwrap();
    wait_for(&mut thread_items, "the answer in the thread", |items| {
        is_sent(items, "and let it dry")
    })
    .await;
    timeline
        .send_location(52.37, 4.89, None, Some("The kiln".to_owned()), false)
        .await
        .unwrap();
    wait_for(&mut items, "the place sent", |items| {
        items
            .iter()
            .any(|item| {
                matches!(
                    item,
                    TimelineItem::Event {
                        event_id: Some(_),
                        body: EventBody::Location { .. },
                        ..
                    }
                )
            })
            .then_some(())
    })
    .await;

    let (on_progress, mut progress) = channel::<ExportProgress>();
    let exported = pip
        .export_room(&room, ExportPeriod::default(), on_progress)
        .await
        .unwrap();
    let last = *progress.borrow_and_update();
    assert_eq!(last.done, Some(1.0), "{last:?}");
    assert_eq!(last.gathered as usize, exported.len(), "{last:?}");
    let said: Vec<_> = exported
        .iter()
        .filter_map(|event| match &event.body {
            EventBody::Text { text, .. } => Some((text.as_str(), event.edited, event.in_thread)),
            EventBody::Location { description, .. } => Some((
                description.as_deref().unwrap_or(""),
                event.edited,
                event.in_thread,
            )),
            _ => None,
        })
        .collect();
    assert_eq!(
        said,
        [
            ("first coat thin", false, false),
            ("second coat thick", true, false),
            ("and let it dry", false, true),
            ("The kiln", false, false),
        ],
    );
    assert!(
        exported
            .windows(2)
            .all(|two| two[0].timestamp <= two[1].timestamp)
    );
    // From its very start: the room's creation is there too.
    assert!(exported.iter().any(|event| matches!(&event.body, EventBody::State { event_type } if event_type == "m.room.create")));

    let (on_progress, _progress) = channel::<ExportProgress>();
    let json: serde_json::Value = serde_json::from_str(
        &pip.export_room_json(&room, ExportPeriod::default(), on_progress)
            .await
            .unwrap(),
    )
    .unwrap();
    assert_eq!(json["room_id"], room.as_str());
    assert!(json.get("period").is_none());
    assert_eq!(json["name"], "Glaze notes");
    assert_eq!(json["events"].as_array().unwrap().len(), exported.len());
    assert!(
        json["events"]
            .as_array()
            .unwrap()
            .iter()
            .any(|event| event["body"]["type"] == "text"
                && event["body"]["text"] == "second coat thick"
                && event["edited"] == true)
    );
}

/// A stretch of a conversation exported: only what was said in it, and the gathering stops
/// once it is back past the stretch's start. How far it has come is told as it goes, in
/// time: rising, between nothing and all while it goes, all at the end.
#[tokio::test(flavor = "multi_thread")]
#[allow(clippy::too_many_lines)] // one story, told in order
async fn a_stretch_of_a_conversation_is_exported_and_its_progress_told() {
    let Some(lab) = lab_url() else { return };
    let dir = tempfile::tempdir().unwrap();
    let store = StoreConfig {
        base: dir.path().to_str().unwrap().to_owned(),
        key: None,
    };
    let run = common::run();
    let rex_name = format!("rex{run}");
    register(&lab, &rex_name, "rex-secret-1").await;
    let (rex, _rex_sub, mut rex_rooms) = syncing(&store, &lab, &rex_name, "rex-secret-1").await;
    let room = rex
        .create_room(Some("Firing log"), &[], false, None)
        .await
        .unwrap();
    wait_for(&mut rex_rooms, "the room", |rooms| {
        find(rooms, &room).map(|_| ())
    })
    .await;
    let token = common::token(&rex);
    let http = reqwest::Client::new();
    // Sends a message over the API, and gives its ID.
    let sends = |text: String| {
        let (http, token, lab, room) = (http.clone(), token.clone(), lab.clone(), room.clone());
        async move {
            let sent: serde_json::Value = http
                .put(format!(
                    "{lab}/_matrix/client/v3/rooms/{room}/send/m.room.message/{}",
                    uuid_like(&text)
                ))
                .bearer_auth(&token)
                .json(&serde_json::json!({"msgtype": "m.text", "body": text}))
                .send()
                .await
                .unwrap()
                .error_for_status()
                .unwrap()
                .json()
                .await
                .unwrap();
            sent["event_id"].as_str().unwrap().to_owned()
        }
    };
    // The same, and gives the time the server gave it.
    let says = |text: String| {
        let (http, token, lab, room) = (http.clone(), token.clone(), lab.clone(), room.clone());
        let sent = sends(text);
        async move {
            let event_id = sent.await;
            let event: serde_json::Value = http
                .get(format!(
                    "{lab}/_matrix/client/v3/rooms/{room}/event/{event_id}"
                ))
                .bearer_auth(&token)
                .send()
                .await
                .unwrap()
                .error_for_status()
                .unwrap()
                .json()
                .await
                .unwrap();
            event["origin_server_ts"].as_u64().unwrap()
        }
    };
    // Every report of an export, kept.
    let told = || {
        let kept = std::sync::Arc::new(std::sync::Mutex::new(Vec::<ExportProgress>::new()));
        let keeping = kept.clone();
        let callback: smaltino_core::Callback<ExportProgress> =
            Box::new(move |progress| keeping.lock().unwrap().push(progress));
        (callback, kept)
    };
    let texts = |exported: &[smaltino_core::ExportedEvent]| -> Vec<String> {
        exported
            .iter()
            .filter_map(|event| match &event.body {
                EventBody::Text { text, .. } => Some(text.clone()),
                _ => None,
            })
            .collect()
    };

    // Pages of the export's (a hundred) more than once over, the stretch among the last of
    // them; said elsewhere while this device is away, so that it holds only the newest when
    // it is back (syncing all along, it would hold all of the room, and an export would have
    // nothing to go back for). (Its own messages: read, so nothing is gone back for to count
    // them.)
    rex.stop_sync().await;
    let loaded = says("load 1".to_owned()).await;
    for n in 2..=250 {
        sends(format!("load {n}")).await;
    }
    tokio::time::sleep(Duration::from_millis(1100)).await;
    let from = says("bisque at 950".to_owned()).await;
    let until = says("glaze at 1240".to_owned()).await;
    tokio::time::sleep(Duration::from_millis(1100)).await;
    for n in 1..=5 {
        says(format!("cooling {n}")).await;
    }
    assert!(until >= from);
    rex.start_sync().await;
    wait_for(&mut rex_rooms, "the newest in the list", |rooms| {
        (find(rooms, &room)?.latest.as_ref()?.text == "cooling 5").then_some(())
    })
    .await;

    // The stretch first, while the device holds no more of the room than sync brought:
    // only what was said in it; and the gathering stopped once back past its start, well
    // before the room's (how much a page brings is the server's and the device's store's to
    // say; once it holds all of the room, one page is all of it).
    let (callback, kept) = told();
    let stretch = rex
        .export_room(
            &room,
            ExportPeriod {
                from: Some(from),
                until: Some(until),
            },
            callback,
        )
        .await
        .unwrap();
    assert_eq!(texts(&stretch), ["bisque at 950", "glaze at 1240"]);
    assert!(
        stretch
            .iter()
            .all(|event| event.timestamp >= from && event.timestamp <= until)
    );
    let reports = kept.lock().unwrap().clone();
    let last = *reports.last().unwrap();
    assert_eq!(last.done, Some(1.0), "{reports:?}");
    assert_eq!(last.gathered as usize, stretch.len(), "{reports:?}");
    let reached = last.reached.unwrap();
    assert!(reached < from && reached > loaded, "{reports:?}");

    // The whole of it: told more than once, rising, between nothing and all on the way, and
    // all of it at the end.
    let (callback, kept) = told();
    let all = rex
        .export_room(&room, ExportPeriod::default(), callback)
        .await
        .unwrap();
    assert_eq!(texts(&all).len(), 257, "{:?}", texts(&all).len());
    let reports = kept.lock().unwrap().clone();
    assert!(reports.len() >= 2, "{reports:?}");
    let first = reports[0];
    let done = first
        .done
        .unwrap_or_else(|| panic!("no share told: {first:?}"));
    assert!(done > 0.0 && done < 1.0, "{reports:?}");
    assert!(first.reached.is_some(), "{reports:?}");
    assert!(
        reports
            .windows(2)
            .all(|two| two[0].done <= two[1].done && two[0].gathered <= two[1].gathered),
        "{reports:?}"
    );
    let last = *reports.last().unwrap();
    assert_eq!(last.done, Some(1.0), "{reports:?}");
    assert_eq!(last.gathered as usize, all.len(), "{reports:?}");

    // From a moment on: what came since. And the JSON says the stretch.
    let (callback, _kept) = told();
    let since = rex
        .export_room(
            &room,
            ExportPeriod {
                from: Some(until),
                until: None,
            },
            callback,
        )
        .await
        .unwrap();
    assert_eq!(
        texts(&since),
        [
            "glaze at 1240",
            "cooling 1",
            "cooling 2",
            "cooling 3",
            "cooling 4",
            "cooling 5"
        ]
    );
    let (callback, _kept) = told();
    let json: serde_json::Value = serde_json::from_str(
        &rex.export_room_json(
            &room,
            ExportPeriod {
                from: Some(from),
                until: Some(until),
            },
            callback,
        )
        .await
        .unwrap(),
    )
    .unwrap();
    assert_eq!(json["period"]["from"], from);
    assert_eq!(json["period"]["until"], until);
    assert_eq!(json["events"].as_array().unwrap().len(), stretch.len());
}

/// A room that was busy while it was only in the list is exported going back through it
/// once. Each answer of the sync that brought less than had come leaves a gap in the room's
/// store, and going back through the room's own timeline went all the way back again from
/// each gap: on the lab asaroton, which answers quickly, 26 times for 157 events, and a big
/// room's export took very long. The export has a
/// timeline of its own, focused on the room's last event.
#[tokio::test(flavor = "multi_thread")]
async fn a_room_busy_out_of_sight_is_exported_going_back_once() {
    let Some(lab) = lab_url() else { return };
    let dir = tempfile::tempdir().unwrap();
    let store = StoreConfig {
        base: dir.path().to_str().unwrap().to_owned(),
        key: None,
    };
    let run = common::run();
    let tia_name = format!("tia{run}");
    register(&lab, &tia_name, "tia-secret-1").await;
    let (tia, _tia_sub, mut tia_rooms) = syncing(&store, &lab, &tia_name, "tia-secret-1").await;
    let room = tia
        .create_room(Some("Busy kiln"), &[], false, None)
        .await
        .unwrap();
    wait_for(&mut tia_rooms, "the room", |rooms| {
        find(rooms, &room).map(|_| ())
    })
    .await;
    // Said elsewhere, one after another, while the room is only in this device's list.
    let token = common::token(&tia);
    let http = reqwest::Client::new();
    for n in 1..=150 {
        http.put(format!(
            "{lab}/_matrix/client/v3/rooms/{room}/send/m.room.message/{}",
            uuid_like(&format!("busy {n}"))
        ))
        .bearer_auth(&token)
        .json(&serde_json::json!({"msgtype": "m.text", "body": format!("busy {n}")}))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap();
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    wait_for(&mut tia_rooms, "the newest in the list", |rooms| {
        (find(rooms, &room)?.latest.as_ref()?.text == "busy 150").then_some(())
    })
    .await;
    // Then opened, as one does before exporting.
    let (on_items, _items) = channel::<Vec<TimelineItem>>();
    let _open = tia.open_timeline(&room, on_items).await.unwrap();

    let kept = std::sync::Arc::new(std::sync::Mutex::new(Vec::<ExportProgress>::new()));
    let keeping = kept.clone();
    let exported = tia
        .export_room(
            &room,
            ExportPeriod::default(),
            Box::new(move |progress| keeping.lock().unwrap().push(progress)),
        )
        .await
        .unwrap();
    let said = exported
        .iter()
        .filter(|event| matches!(&event.body, EventBody::Text { text, .. } if text.starts_with("busy ")))
        .count();
    assert_eq!(said, 150);
    // Pages of a hundred: twice back, and the room's start (a page or two more at most).
    let reports = kept.lock().unwrap().clone();
    assert!(
        reports.len() <= 4,
        "{} pages back: {reports:?}",
        reports.len()
    );
    assert_eq!(reports.last().unwrap().done, Some(1.0));
}

/// Going to a date: the first event on or after a moment, the room's very start for the
/// beginning, and nothing for a moment after the last.
#[tokio::test(flavor = "multi_thread")]
async fn the_first_event_from_a_moment_on_is_found() {
    let Some(lab) = lab_url() else { return };
    let dir = tempfile::tempdir().unwrap();
    let store = StoreConfig {
        base: dir.path().to_str().unwrap().to_owned(),
        key: None,
    };
    let run = common::run();
    let wyn_name = format!("wyn{run}");
    register(&lab, &wyn_name, "wyn-secret-1").await;
    let (wyn, _wyn_sub, _wyn_rooms) = syncing(&store, &lab, &wyn_name, "wyn-secret-1").await;
    let room = wyn
        .create_room(Some("Kiln log"), &[], true, None)
        .await
        .unwrap();
    let (on_items, mut items) = channel::<Vec<TimelineItem>>();
    let timeline = wyn.open_timeline(&room, on_items).await.unwrap();
    let sent = |items: &[TimelineItem], wanted: &str| {
        items.iter().find_map(|item| match item {
            // As the server has it, with the server's time: what a device shows of what it
            // sent has the device's own until then, which can be well before (the first
            // message of an encrypted room waits for its key to be shared).
            TimelineItem::Event {
                event_id: Some(event_id),
                timestamp,
                body: EventBody::Text { text, .. },
                send_state: None,
                ..
            } if text == wanted => Some((event_id.clone(), *timestamp)),
            _ => None,
        })
    };
    timeline.send_text("lit at six").await.unwrap();
    let (_, lit) = wait_for(&mut items, "the first sent", |items| {
        sent(items, "lit at six")
    })
    .await;
    tokio::time::sleep(Duration::from_millis(1100)).await;
    timeline.send_text("1200 degrees by nine").await.unwrap();
    let (hot, hot_at) = wait_for(&mut items, "the second sent", |items| {
        sent(items, "1200 degrees by nine")
    })
    .await;
    assert!(hot_at > lit + 1, "{lit} {hot_at}");

    let between = lit + (hot_at - lit) / 2;
    assert_eq!(wyn.event_at(&room, between).await.unwrap(), Some(hot));
    let start = wyn
        .event_at(&room, 0)
        .await
        .unwrap()
        .expect("the room's start");
    let first = items.borrow().iter().find_map(|item| match item {
        TimelineItem::Event {
            event_id: Some(id),
            body: EventBody::State { event_type },
            ..
        } if event_type == "m.room.create" => Some(id.clone()),
        _ => None,
    });
    if let Some(first) = first {
        assert_eq!(start, first);
    }
    assert_eq!(wyn.event_at(&room, hot_at + 60_000).await.unwrap(), None);
}

/// A room left on another device while this app was closed moves from its saved list to
/// the archive after restore. A room the user stayed in must survive the same sync.
#[tokio::test(flavor = "multi_thread")]
async fn a_room_left_elsewhere_while_closed_is_archived_after_restore() {
    let Some(lab) = lab_url() else { return };
    let dir = tempfile::tempdir().unwrap();
    let store = StoreConfig {
        base: dir.path().to_str().unwrap().to_owned(),
        key: None,
    };
    let name = format!("coldleave{}", common::run());
    let password = "cold-leave-secret-1";
    register(&lab, &name, password).await;
    let (other, _other_sub, _) = syncing(&store, &lab, &name, password).await;
    let studio = other
        .create_room(Some("Old studio"), &[], false, None)
        .await
        .unwrap();
    let kiln = other
        .create_room(Some("Kiln club"), &[], false, None)
        .await
        .unwrap();
    let (app, sub, mut rooms) = syncing(&store, &lab, &name, password).await;
    assert_ne!(other.device_id(), app.device_id());
    let joined = |rooms: &[RoomSummary], id: &str| {
        find(rooms, id).is_some_and(|room| room.membership == Membership::Joined)
    };
    wait_for(&mut rooms, "both rooms before shutdown", |rooms| {
        (joined(rooms, &studio) && joined(rooms, &kiln)).then_some(())
    })
    .await;

    let session = put_away(app, sub).await;
    other.leave_room(&studio).await.unwrap();
    let message = "The kiln is warm.";
    api_say(&lab, &token(&other), &kiln, message).await;

    let app = App::restore(session, None).await.unwrap();
    let (on_rooms, mut rooms) = channel::<Vec<RoomSummary>>();
    let _sub = app.subscribe_rooms(Box::new(move |list| on_rooms(list.rooms)));
    app.start_sync().await;
    wait_for(&mut rooms, "a message sent after the leave", |rooms| {
        find(rooms, &kiln)?
            .latest
            .as_ref()
            .filter(|item| item.text == message)
            .map(|_| ())
    })
    .await;
    let started = tokio::time::Instant::now();
    loop {
        let left = app.left_rooms().await.unwrap();
        {
            let rooms = rooms.borrow();
            if find(&rooms, &studio).is_none()
                && joined(&rooms, &kiln)
                && left.len() == 1
                && left[0].room_id == studio
                && left[0].name == "Old studio"
            {
                break;
            }
            assert!(
                started.elapsed() < TIMEOUT,
                "after restore: studio in list = {}, kiln joined = {}, archive = {left:?}",
                find(&rooms, &studio).is_some(),
                joined(&rooms, &kiln)
            );
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

/// While the member's device is closed, one room bans them and another invites them
/// back. Only the ban belongs in the archive and the renewed invitation can be accepted.
#[tokio::test(flavor = "multi_thread")]
async fn a_ban_and_a_renewed_invitation_while_closed_stay_distinct_after_restore() {
    let Some(lab) = lab_url() else { return };
    let dir = tempfile::tempdir().unwrap();
    let store = StoreConfig {
        base: dir.path().to_str().unwrap().to_owned(),
        key: None,
    };
    let run = common::run();
    let (moderator_name, member_name) = (format!("moderator{run}"), format!("member{run}"));
    register(&lab, &moderator_name, "moderator-secret-1").await;
    let member_id = register(&lab, &member_name, "member-secret-1").await;
    let (moderator, _mod_sub, _) =
        syncing(&store, &lab, &moderator_name, "moderator-secret-1").await;
    let invite = [member_id.to_string()];
    let banned = moderator
        .create_room(Some("Workshop"), &invite, false, None)
        .await
        .unwrap();
    let renewed = moderator
        .create_room(Some("Open studio"), &invite, false, None)
        .await
        .unwrap();
    // The device under test has seen both memberships through sync. Joining from a
    // different device also keeps the process's just-accepted invitation cache out of setup.
    let other_device = api_login(&lab, &member_name, "member-secret-1").await;
    for room in [&banned, &renewed] {
        api_join(&lab, &other_device, room).await;
    }
    let (member, sub, mut rooms) = syncing(&store, &lab, &member_name, "member-secret-1").await;
    wait_for(&mut rooms, "both rooms joined before shutdown", |rooms| {
        [&banned, &renewed]
            .iter()
            .all(|id| find(rooms, id).is_some_and(|r| r.membership == Membership::Joined))
            .then_some(())
    })
    .await;
    let session = put_away(member, sub).await;
    moderator
        .ban_member(&banned, member_id.as_str(), None)
        .await
        .unwrap();
    moderator
        .remove_member(&renewed, member_id.as_str())
        .await
        .unwrap();
    moderator
        .invite(&renewed, member_id.as_str())
        .await
        .unwrap();

    let member = App::restore(session, None).await.unwrap();
    let (on_rooms, mut rooms) = channel::<Vec<RoomSummary>>();
    let _sub = member.subscribe_rooms(Box::new(move |list| on_rooms(list.rooms)));
    member.start_sync().await;
    wait_for(
        &mut rooms,
        "ban out of the list and renewed invitation visible",
        |rooms| {
            (find(rooms, &banned).is_none()
                && find(rooms, &renewed).is_some_and(|r| r.membership == Membership::Invited))
            .then_some(())
        },
    )
    .await;
    let archive = member.left_rooms().await.unwrap();
    assert_eq!(archive.len(), 1, "{archive:?}");
    assert_eq!(archive[0].room_id, banned);
    assert!(archive[0].banned, "{archive:?}");
    member.join_room(&renewed).await.unwrap();
    wait_for(&mut rooms, "renewed invitation accepted", |rooms| {
        find(rooms, &renewed)
            .filter(|r| r.membership == Membership::Joined)
            .map(|_| ())
    })
    .await;
}

/// A room left stands among the rooms left, not in the list; forgotten, it is gone from
/// there too, and from the device, also when it is forgotten the moment it is left. Invited
/// again later, the user joins and reads it as before, without starting the app again.
#[tokio::test(flavor = "multi_thread")]
#[allow(clippy::too_many_lines)] // one story, told in order
async fn a_room_left_is_listed_and_forgotten() {
    let Some(lab) = lab_url() else { return };
    let dir = tempfile::tempdir().unwrap();
    let store = StoreConfig {
        base: dir.path().to_str().unwrap().to_owned(),
        key: None,
    };
    let run = common::run();
    let (xan_name, yuk_name) = (format!("xian{run}"), format!("yuki{run}"));
    register(&lab, &xan_name, "xian-secret-1").await;
    let yuk_id = register(&lab, &yuk_name, "yuki-secret-1").await;
    let (xan, _xan_sub, _xan_rooms) = syncing(&store, &lab, &xan_name, "xian-secret-1").await;
    let (yuk, _yuk_sub, mut yuk_rooms) = syncing(&store, &lab, &yuk_name, "yuki-secret-1").await;
    let room = xan
        .create_room(Some("Old glazes"), &[yuk_id.to_string()], true, None)
        .await
        .unwrap();
    wait_for(&mut yuk_rooms, "yuki's invitation", |rooms| {
        find(rooms, &room).map(|_| ())
    })
    .await;
    yuk.join_room(&room).await.unwrap();
    wait_until_known(&xan, &yuk).await;
    let (on_xan, _xan_items) = channel::<Vec<TimelineItem>>();
    let xan_timeline = xan.open_timeline(&room, on_xan).await.unwrap();
    xan_timeline.send_text("ash glaze notes").await.unwrap();

    yuk.leave_room(&room).await.unwrap();
    wait_for(&mut yuk_rooms, "the room out of yuki's list", |rooms| {
        find(rooms, &room).is_none().then_some(())
    })
    .await;
    let mut left = Vec::new();
    for _ in 0..100 {
        left = yuk.left_rooms().await.unwrap();
        if left.iter().any(|r| r.room_id == room) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    let old = left
        .iter()
        .find(|r| r.room_id == room)
        .expect("the room among those left");
    assert_eq!(old.name, "Old glazes");
    assert!(!old.banned && !old.is_direct);

    yuk.forget_room(&room).await.unwrap();
    assert!(
        !yuk.left_rooms()
            .await
            .unwrap()
            .iter()
            .any(|r| r.room_id == room)
    );
    // The device let go of it as well: there is nothing left of it to forget once more.
    let again = yuk.forget_room(&room).await;
    assert!(
        matches!(again, Err(smaltino_core::Error::UnknownRoom(_))),
        "{again:?}"
    );
    // Nor does what sync brings next set it up again. Forgotten before sync had brought the
    // leave, it was back on the device, among the rooms left, once the leave came: on Synapse
    // every time, on asaroton now and then; and while the SDK took that answer in, it was
    // there as joined, and the forgetting once more above failed (2026-12-19).
    let id = matrix_sdk::ruma::RoomId::parse(&room).unwrap();
    for _ in 0..20 {
        tokio::time::sleep(Duration::from_millis(100)).await;
        let back = yuk.client().get_room(&id).map(|r| r.state());
        assert!(back.is_none(), "the room forgotten is back, {back:?}");
    }
    assert!(
        !yuk.left_rooms()
            .await
            .unwrap()
            .iter()
            .any(|r| r.room_id == room)
    );

    // Invited again: joined, and the conversation there to read.
    xan.invite(&room, yuk_id.as_str()).await.unwrap();
    wait_for(&mut yuk_rooms, "yuki invited again", |rooms| {
        find(rooms, &room)
            .filter(|r| r.membership == Membership::Invited)
            .map(|_| ())
    })
    .await;
    yuk.join_room(&room).await.unwrap();
    let (on_yuk, mut yuk_items) = channel::<Vec<TimelineItem>>();
    let yuk_timeline = yuk.open_timeline(&room, on_yuk).await.unwrap();
    xan_timeline.send_text("and the new ones").await.unwrap();
    wait_for(
        &mut yuk_items,
        "the conversation, after joining again",
        |items| has_text(items, "and the new ones"),
    )
    .await;
    drop(yuk_timeline);
}

/// An invitation declined is gone from the device, and does not come back among the rooms
/// left once sync brings the decline. Invited again, the user has an invitation as any
/// other, and joins.
///
/// The SDK forgets an invitation it declines as soon as the server has taken the decline,
/// before sync brings it; the answer that brought it set the room up again, as left (a room
/// left and forgotten at once came back the same way: `a_room_left_is_listed_and_forgotten`).
/// Back among the rooms left in 6 runs of 6 of this test against each lab server, before
/// the core declined and forgot an invitation itself (2026-12-19).
#[tokio::test(flavor = "multi_thread")]
async fn a_declined_invitation_stays_out_of_the_rooms_left() {
    let Some(lab) = lab_url() else { return };
    let dir = tempfile::tempdir().unwrap();
    let store = StoreConfig {
        base: dir.path().to_str().unwrap().to_owned(),
        key: None,
    };
    let run = common::run();
    let (host_name, guest_name) = (format!("nayeli{run}"), format!("oskar{run}"));
    register(&lab, &host_name, "nayeli-secret-1").await;
    let guest_id = register(&lab, &guest_name, "oskar-secret-1").await;
    let (host, _host_sub, _host_rooms) = syncing(&store, &lab, &host_name, "nayeli-secret-1").await;
    let (guest, _guest_sub, mut guest_rooms) =
        syncing(&store, &lab, &guest_name, "oskar-secret-1").await;
    let room = host
        .create_room(Some("Raku firing"), &[guest_id.to_string()], true, None)
        .await
        .unwrap();
    let invited = |rooms: &Vec<RoomSummary>| {
        find(rooms, &room)
            .filter(|r| r.membership == Membership::Invited)
            .map(|_| ())
    };
    wait_for(&mut guest_rooms, "oskar's invitation", invited).await;

    let started = std::time::Instant::now();
    guest.leave_room(&room).await.unwrap();
    eprintln!("{:>6} ms  declined", started.elapsed().as_millis());
    let id = matrix_sdk::ruma::RoomId::parse(&room).unwrap();
    for _ in 0..20 {
        let back = guest.client().get_room(&id).map(|r| r.state());
        assert!(back.is_none(), "the declined invitation is back, {back:?}");
        let left = guest.left_rooms().await.unwrap();
        assert!(
            !left.iter().any(|r| r.room_id == room),
            "the declined invitation among the rooms left: {left:?}"
        );
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    wait_for(&mut guest_rooms, "the declined invitation gone", |rooms| {
        find(rooms, &room).is_none().then_some(())
    })
    .await;

    // Invited again: an invitation as any other, and joined.
    host.invite(&room, guest_id.as_str()).await.unwrap();
    wait_for(&mut guest_rooms, "oskar invited again", invited).await;
    guest.join_room(&room).await.unwrap();
    wait_for(&mut guest_rooms, "oskar in the room", |rooms| {
        find(rooms, &room)
            .filter(|r| r.membership == Membership::Joined)
            .map(|_| ())
    })
    .await;
}

/// Someone who joined a room on this device and is out of it again, by leaving, by being
/// removed or by being banned, and is invited back seconds later has an invitation in the
/// list, not the room as joined; accepting it joins them again. Until 2026-12-18 the list
/// went on showing the room as joined, while the SDK had it as an invitation: the mark
/// that a room was joined through this device a moment ago (`accepted_lately` in
/// src/rooms.rs), which keeps an older picture of the room as an invitation out of the list,
/// outlived the leave for two minutes, and the list was not drawn again when the mark was
/// let go of.
#[tokio::test(flavor = "multi_thread")]
#[allow(clippy::too_many_lines)] // one story, told in order
async fn invited_back_moments_after_leaving_is_an_invitation() {
    let Some(lab) = lab_url() else { return };
    let dir = tempfile::tempdir().unwrap();
    let store = StoreConfig {
        base: dir.path().to_str().unwrap().to_owned(),
        key: None,
    };
    let run = common::run();
    let (host_name, guest_name) = (format!("reinviter{run}"), format!("rejoiner{run}"));
    register(&lab, &host_name, "reinviter-secret-1").await;
    let guest_id = register(&lab, &guest_name, "rejoiner-secret-1").await;
    let (host, _host_sub, _host_rooms) =
        syncing(&store, &lab, &host_name, "reinviter-secret-1").await;
    let (guest, _guest_sub, mut guest_rooms) =
        syncing(&store, &lab, &guest_name, "rejoiner-secret-1").await;
    let invite = [guest_id.to_string()];
    let mut rooms = Vec::new();
    for name in ["Kiln rota", "Clay orders", "Glaze tests"] {
        let room = host
            .create_room(Some(name), &invite, false, None)
            .await
            .unwrap();
        wait_for(
            &mut guest_rooms,
            &format!("the invitation to {name}"),
            |rooms| {
                find(rooms, &room)
                    .filter(|r| r.membership == Membership::Invited)
                    .map(|_| ())
            },
        )
        .await;
        guest.join_room(&room).await.unwrap();
        wait_for(&mut guest_rooms, &format!("{name} joined"), |rooms| {
            find(rooms, &room)
                .filter(|r| r.membership == Membership::Joined)
                .map(|_| ())
        })
        .await;
        rooms.push(room);
    }
    let [left, removed, banned] = &rooms[..] else {
        unreachable!()
    };
    let state = |room: &str| {
        let id = <&matrix_sdk::ruma::RoomId>::try_from(room).unwrap();
        guest.client().get_room(id).map(|r| r.state())
    };

    // Out of one by leaving it, and invited back.
    guest.leave_room(left).await.unwrap();
    wait_for(&mut guest_rooms, "the room left out of the list", |rooms| {
        find(rooms, left).is_none().then_some(())
    })
    .await;
    host.invite(left, guest_id.as_str()).await.unwrap();
    wait_for(&mut guest_rooms, "invited back after leaving", |rooms| {
        find(rooms, left)
            .filter(|r| r.membership == Membership::Invited)
            .map(|_| ())
    })
    .await;

    // Out of the next by being removed, and invited back once that has reached the device.
    host.remove_member(removed, guest_id.as_str())
        .await
        .unwrap();
    wait_for(
        &mut guest_rooms,
        "the room he was removed from out of the list",
        |rooms| find(rooms, removed).is_none().then_some(()),
    )
    .await;
    host.invite(removed, guest_id.as_str()).await.unwrap();
    wait_for(
        &mut guest_rooms,
        "invited back after being removed",
        |rooms| {
            find(rooms, removed)
                .filter(|r| r.membership == Membership::Invited)
                .map(|_| ())
        },
    )
    .await;

    // Banned from the last, and let back and invited at once: the device may hear of all
    // three in one answer, and never see the room as left.
    host.ban_member(banned, guest_id.as_str(), None)
        .await
        .unwrap();
    host.unban_member(banned, guest_id.as_str()).await.unwrap();
    host.invite(banned, guest_id.as_str()).await.unwrap();
    wait_for(&mut guest_rooms, "invited back after a ban", |rooms| {
        find(rooms, banned)
            .filter(|r| r.membership == Membership::Invited)
            .map(|_| ())
    })
    .await;
    for room in &rooms {
        assert_eq!(state(room), Some(matrix_sdk::RoomState::Invited));
    }

    // Each invitation accepted: joined again.
    for room in &rooms {
        guest.join_room(room).await.unwrap();
        wait_for(&mut guest_rooms, "joined again", |rooms| {
            find(rooms, room)
                .filter(|r| r.membership == Membership::Joined)
                .map(|_| ())
        })
        .await;
        assert_eq!(state(room), Some(matrix_sdk::RoomState::Joined));
    }
}

const MATRIX_EMOJI: &str = "m.recent_emoji";
const ELEMENT_EMOJI: &str = "io.element.recent_emoji";

/// A client writing just one of the two formats, without the app's mirroring.
async fn put_emoji_list(app: &App, kind: &str, content: &serde_json::Value) {
    app.client()
        .account()
        .set_account_data_raw(kind.into(), Raw::new(content).unwrap().cast_unchecked())
        .await
        .unwrap();
}

/// Wait for the exact event on the receiving device. The displayed order alone cannot
/// tell two counts apart, or an explicit clear from an account that has yet to sync.
async fn wait_for_emoji_list(app: &App, kind: &str, expected: &serde_json::Value) {
    let started = std::time::Instant::now();
    loop {
        let held = app
            .client()
            .account()
            .account_data_raw(kind.into())
            .await
            .unwrap()
            .map(|raw| serde_json::from_str::<serde_json::Value>(raw.json().get()).unwrap());
        if held.as_ref() == Some(expected) {
            return;
        }
        assert!(
            started.elapsed() < TIMEOUT,
            "expected {kind} {expected}, last received {held:?}"
        );
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

/// The emoji picked are the account's: picked on one device, offered on the other, the most
/// often picked first and of those picked as often the latest; on the device that picked,
/// counted at once. Both account formats keep the order they were last picked in.
#[tokio::test(flavor = "multi_thread")]
async fn the_emoji_picked_most_often_are_shared_between_devices() {
    use serde_json::json;

    let Some(lab) = lab_url() else { return };
    let dir = tempfile::tempdir().unwrap();
    let store = StoreConfig {
        base: dir.path().to_str().unwrap().to_owned(),
        key: None,
    };
    let name = format!("zora{}", common::run());
    let zora = register(&lab, &name, "zora-secret-1").await;
    let (phone, _phone_sub, _phone_rooms) = syncing(&store, &lab, &name, "zora-secret-1").await;
    let (laptop, _laptop_sub, _laptop_rooms) = syncing(&store, &lab, &name, "zora-secret-1").await;
    assert_eq!(laptop.recent_emoji_if_set().await.unwrap(), None);
    assert_eq!(laptop.recent_emoji().await.unwrap(), Vec::<String>::new());

    phone.emoji_picked("🎉").await.unwrap();
    phone.emoji_picked("👍").await.unwrap();
    phone.emoji_picked("🎉").await.unwrap();
    let first = json!({"recent_emoji": [
        {"emoji": "🎉", "total": 2}, {"emoji": "👍", "total": 1}
    ]});
    wait_for_emoji_list(&laptop, MATRIX_EMOJI, &first).await;
    assert_eq!(laptop.recent_emoji().await.unwrap(), ["🎉", "👍"]);

    // Picked once, just now: behind the one picked twice before it, and ahead of the one
    // picked once before it. On the device that picked it at once, before sync brings the
    // account's list back.
    laptop.emoji_picked("🚀").await.unwrap();
    assert_eq!(laptop.recent_emoji().await.unwrap(), ["🎉", "🚀", "👍"]);
    let next = json!({"recent_emoji": [
        {"emoji": "🚀", "total": 1}, {"emoji": "🎉", "total": 2}, {"emoji": "👍", "total": 1}
    ]});
    wait_for_emoji_list(&phone, MATRIX_EMOJI, &next).await;
    assert_eq!(phone.recent_emoji().await.unwrap(), ["🎉", "🚀", "👍"]);

    // Picked a second time: as often as the first, and later, so ahead of it; counted at
    // once on the device that picked, and so it stays once the account's list comes back.
    phone.emoji_picked("👍").await.unwrap();
    assert_eq!(phone.recent_emoji().await.unwrap(), ["👍", "🎉", "🚀"]);
    let stable = json!({"recent_emoji": [
        {"emoji": "👍", "total": 2}, {"emoji": "🚀", "total": 1}, {"emoji": "🎉", "total": 2}
    ]});
    wait_for_emoji_list(&laptop, MATRIX_EMOJI, &stable).await;
    assert_eq!(laptop.recent_emoji().await.unwrap(), ["👍", "🎉", "🚀"]);
    wait_for_emoji_list(&phone, MATRIX_EMOJI, &stable).await;
    assert_eq!(phone.recent_emoji().await.unwrap(), ["👍", "🎉", "🚀"]);

    // At the server, the same picks as Matrix objects and Element tuples.
    let kept = async |kind: &str| {
        reqwest::Client::new()
            .get(format!(
                "{lab}/_matrix/client/v3/user/{zora}/account_data/{kind}"
            ))
            .bearer_auth(token(&phone))
            .send()
            .await
            .expect("lab server reachable")
            .error_for_status()
            .unwrap()
            .json::<serde_json::Value>()
            .await
            .unwrap()
    };
    assert_eq!(kept(MATRIX_EMOJI).await, stable);
    assert_eq!(
        kept(ELEMENT_EMOJI).await,
        json!({ "recent_emoji": [["👍", 2], ["🚀", 1], ["🎉", 2]] })
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn recent_emoji_migrates_on_the_next_pick_and_honours_a_stable_clear() {
    use serde_json::json;

    let Some(lab) = lab_url() else { return };
    let dir = tempfile::tempdir().unwrap();
    let store = StoreConfig {
        base: dir.path().to_str().unwrap().to_owned(),
        key: None,
    };
    let name = format!("picksmigrate{}", common::run());
    register(&lab, &name, "picksmigrate-secret-1").await;
    let (phone, _phone_sub, _phone_rooms) =
        syncing(&store, &lab, &name, "picksmigrate-secret-1").await;
    let (laptop, _laptop_sub, _laptop_rooms) =
        syncing(&store, &lab, &name, "picksmigrate-secret-1").await;

    let old = json!({"recent_emoji": [["👍", 1], ["🦊", 2]]});
    put_emoji_list(&laptop, ELEMENT_EMOJI, &old).await;
    wait_for_emoji_list(&phone, ELEMENT_EMOJI, &old).await;
    assert_eq!(
        phone.recent_emoji_if_set().await.unwrap().unwrap(),
        ["🦊", "👍"]
    );
    assert_eq!(phone.recent_emoji().await.unwrap(), ["🦊", "👍"]);
    assert!(
        phone
            .client()
            .account()
            .fetch_account_data(MATRIX_EMOJI.into())
            .await
            .unwrap()
            .is_none()
    );

    // The first pick counts once, including when it brings two totals level.
    phone.emoji_picked("👍").await.unwrap();
    assert_eq!(phone.recent_emoji().await.unwrap(), ["👍", "🦊"]);
    let migrated = json!({"recent_emoji": [
        {"emoji": "👍", "total": 2}, {"emoji": "🦊", "total": 2}
    ]});
    wait_for_emoji_list(&laptop, MATRIX_EMOJI, &migrated).await;
    wait_for_emoji_list(
        &laptop,
        ELEMENT_EMOJI,
        &json!({"recent_emoji": [["👍", 2], ["🦊", 2]]}),
    )
    .await;
    assert_eq!(laptop.recent_emoji().await.unwrap(), ["👍", "🦊"]);

    // A Matrix client clears its list. The still populated Element list must neither
    // reappear in the picker nor be copied back on the next pick.
    let empty = json!({"recent_emoji": []});
    put_emoji_list(&phone, MATRIX_EMOJI, &empty).await;
    wait_for_emoji_list(&laptop, MATRIX_EMOJI, &empty).await;
    assert_eq!(laptop.recent_emoji_if_set().await.unwrap(), Some(vec![]));
    assert_eq!(laptop.recent_emoji().await.unwrap(), Vec::<String>::new());
    laptop.emoji_picked("🚀").await.unwrap();
    assert_eq!(laptop.recent_emoji().await.unwrap(), ["🚀"]);
    wait_for_emoji_list(
        &phone,
        MATRIX_EMOJI,
        &json!({"recent_emoji": [{"emoji": "🚀", "total": 1}]}),
    )
    .await;
    assert_eq!(phone.recent_emoji().await.unwrap(), ["🚀"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn recent_emoji_syncs_stable_only_changes_and_keeps_each_history() {
    use serde_json::json;

    let Some(lab) = lab_url() else { return };
    let dir = tempfile::tempdir().unwrap();
    let store = StoreConfig {
        base: dir.path().to_str().unwrap().to_owned(),
        key: None,
    };
    let name = format!("pickssync{}", common::run());
    register(&lab, &name, "pickssync-secret-1").await;
    let (phone, _phone_sub, _phone_rooms) =
        syncing(&store, &lab, &name, "pickssync-secret-1").await;
    let (laptop, _laptop_sub, _laptop_rooms) =
        syncing(&store, &lab, &name, "pickssync-secret-1").await;

    // Only the stable event exists. Its totals seed the first Element write.
    let stable = json!({"recent_emoji": [
        {"emoji": "🚀", "total": 1}, {"emoji": "👍", "total": 2}
    ]});
    put_emoji_list(&laptop, MATRIX_EMOJI, &stable).await;
    wait_for_emoji_list(&phone, MATRIX_EMOJI, &stable).await;
    assert_eq!(phone.recent_emoji().await.unwrap(), ["👍", "🚀"]);
    phone.emoji_picked("🚀").await.unwrap();
    assert_eq!(phone.recent_emoji().await.unwrap(), ["🚀", "👍"]);
    wait_for_emoji_list(
        &laptop,
        ELEMENT_EMOJI,
        &json!({"recent_emoji": [["🚀", 2], ["👍", 2]]}),
    )
    .await;
    wait_for_emoji_list(
        &laptop,
        MATRIX_EMOJI,
        &json!({"recent_emoji": [
            {"emoji": "🚀", "total": 2}, {"emoji": "👍", "total": 2}
        ]}),
    )
    .await;

    // Other clients have since written their own lists. Preserve an unknown emoji
    // even though it cannot be offered, and extensions on the event and the pick.
    let unknown = json!({"emoji": "future-emoji", "total": 42, "org.example.tag": "keep"});
    let extended = json!({"org.example.version": 3, "recent_emoji": [
        unknown, {"emoji": "👍", "total": 3}, {"emoji": "🚀", "total": 2, "org.example.tag": "rocket"}
    ]});
    put_emoji_list(&laptop, MATRIX_EMOJI, &extended).await;
    wait_for_emoji_list(&phone, MATRIX_EMOJI, &extended).await;
    assert_eq!(phone.recent_emoji().await.unwrap(), ["👍", "🚀"]);
    let divergent = json!({"recent_emoji": [["🦊", 50], ["🚀", 9]]});
    put_emoji_list(&laptop, ELEMENT_EMOJI, &divergent).await;
    wait_for_emoji_list(&phone, ELEMENT_EMOJI, &divergent).await;
    assert_eq!(phone.recent_emoji().await.unwrap(), ["👍", "🚀"]);

    phone.emoji_picked("🚀").await.unwrap();
    assert_eq!(phone.recent_emoji().await.unwrap(), ["🚀", "👍"]);
    let updated = json!({"org.example.version": 3, "recent_emoji": [
        {"emoji": "🚀", "total": 3, "org.example.tag": "rocket"}, unknown, {"emoji": "👍", "total": 3}
    ]});
    wait_for_emoji_list(&laptop, MATRIX_EMOJI, &updated).await;
    wait_for_emoji_list(
        &laptop,
        ELEMENT_EMOJI,
        &json!({"recent_emoji": [["🚀", 10], ["🦊", 50]]}),
    )
    .await;
    assert_eq!(laptop.recent_emoji().await.unwrap(), ["🚀", "👍"]);
}

/// Hiding pictures from strangers: when pictures show by themselves, and whether
/// invitations show pictures, kept with the account: set on one device, held on the other,
/// which hears of the change.
#[tokio::test(flavor = "multi_thread")]
async fn pictures_are_hidden_as_the_account_says() {
    let Some(lab) = lab_url() else { return };
    let dir = tempfile::tempdir().unwrap();
    let store = StoreConfig {
        base: dir.path().to_str().unwrap().to_owned(),
        key: None,
    };
    let name = format!("zyta{}", common::run());
    register(&lab, &name, "zyta-secret-1").await;
    let (phone, _phone_sub, _phone_rooms) = syncing(&store, &lab, &name, "zyta-secret-1").await;
    let (laptop, _laptop_sub, _laptop_rooms) = syncing(&store, &lab, &name, "zyta-secret-1").await;
    // Nothing kept: pictures show by themselves in private rooms only, stricter than the
    // proposal's "everywhere" (what the app stores ask: a filter for what may offend).
    let at_first = smaltino_core::PictureRules {
        media: smaltino_core::ShowMedia::PrivateRooms,
        invite_pictures: true,
        media_chosen: false,
    };
    assert_eq!(laptop.picture_rules().await.unwrap(), at_first);
    let (on_rules, mut rules) = channel::<Option<smaltino_core::PictureRules>>();
    let _rules_sub = laptop
        .subscribe_picture_rules(Box::new(move |told| on_rules(Some(told))))
        .await
        .unwrap();

    let now = phone
        .set_media_shown(smaltino_core::ShowMedia::Always)
        .await
        .unwrap();
    assert_eq!(now.media, smaltino_core::ShowMedia::Always);
    let now = phone.set_invite_pictures(false).await.unwrap();
    assert_eq!(
        now,
        smaltino_core::PictureRules {
            media: smaltino_core::ShowMedia::Always,
            invite_pictures: false,
            media_chosen: true,
        }
    );
    wait_for(&mut rules, "the laptop told", |told| {
        (*told == Some(now)).then_some(())
    })
    .await;
    assert_eq!(laptop.picture_rules().await.unwrap(), now);
    let never = phone
        .set_media_shown(smaltino_core::ShowMedia::Never)
        .await
        .unwrap();
    assert_eq!(never.media, smaltino_core::ShowMedia::Never);
    assert!(!never.invite_pictures);
}

/// The media preview config's two names: Matrix 1.20's, and MSC4278's before it.
const MEDIA_CONFIG_STABLE: &str = "m.media_preview_config";
const MEDIA_CONFIG_UNSTABLE: &str = "io.element.msc4278.media_preview_config";

/// The account's media preview config as the server keeps it, by its type: `None` where
/// there is none.
async fn media_config_kept(
    lab: &str,
    app: &App,
    user: &str,
    kind: &str,
) -> Option<serde_json::Value> {
    let response = reqwest::Client::new()
        .get(format!(
            "{lab}/_matrix/client/v3/user/{user}/account_data/{kind}"
        ))
        .bearer_auth(token(app))
        .send()
        .await
        .expect("lab server reachable");
    if response.status() == reqwest::StatusCode::NOT_FOUND {
        return None;
    }
    let content: serde_json::Value = response.error_for_status().unwrap().json().await.unwrap();
    // (A server may keep an emptied event as `{}`.)
    (content != serde_json::json!({})).then_some(content)
}

/// Where nothing is chosen, the apps offer the choice of when pictures show once (by the
/// latest that waits); a choice made is kept under both of the config's names, Matrix 1.20's
/// `m.media_preview_config` and the proposal's, with the same content, so that clients of
/// either age read it, and what invitations show stays as it was.
#[tokio::test(flavor = "multi_thread")]
async fn the_picture_choice_is_kept_under_both_names() {
    let Some(lab) = lab_url() else { return };
    let dir = tempfile::tempdir().unwrap();
    let store = StoreConfig {
        base: dir.path().to_str().unwrap().to_owned(),
        key: None,
    };
    let name = format!("ysolde{}", common::run());
    let ysolde = register(&lab, &name, "ysolde-secret-1").await;
    let (app, _sub, _rooms) = syncing(&store, &lab, &name, "ysolde-secret-1").await;
    let user = ysolde.as_str();

    // Nothing chosen yet, by any client: the choice is to be offered.
    let at_first = app.picture_rules().await.unwrap();
    assert!(!at_first.media_chosen, "nothing chosen: {at_first:?}");
    assert_eq!(at_first.media, smaltino_core::ShowMedia::PrivateRooms);

    // What invitations show, chosen first, is kept under both names; pictures in
    // conversations are still not chosen.
    let rules = app.set_invite_pictures(false).await.unwrap();
    assert!(!rules.media_chosen, "only invitations chosen: {rules:?}");
    let invitations = serde_json::json!({ "invite_avatars": "off" });
    assert_eq!(
        media_config_kept(&lab, &app, user, MEDIA_CONFIG_STABLE).await,
        Some(invitations.clone())
    );
    assert_eq!(
        media_config_kept(&lab, &app, user, MEDIA_CONFIG_UNSTABLE).await,
        Some(invitations)
    );

    // "Keep as is": private rooms, written out, under both names, invitations as they were.
    let rules = app
        .set_media_shown(smaltino_core::ShowMedia::PrivateRooms)
        .await
        .unwrap();
    assert!(rules.media_chosen, "chosen now: {rules:?}");
    assert_eq!(rules.media, smaltino_core::ShowMedia::PrivateRooms);
    assert!(!rules.invite_pictures);
    let kept = serde_json::json!({ "media_previews": "private", "invite_avatars": "off" });
    assert_eq!(
        media_config_kept(&lab, &app, user, MEDIA_CONFIG_STABLE).await,
        Some(kept.clone())
    );
    assert_eq!(
        media_config_kept(&lab, &app, user, MEDIA_CONFIG_UNSTABLE).await,
        Some(kept)
    );

    // "Always show": the same, with pictures on.
    let rules = app
        .set_media_shown(smaltino_core::ShowMedia::Always)
        .await
        .unwrap();
    assert_eq!(rules.media, smaltino_core::ShowMedia::Always);
    assert!(rules.media_chosen && !rules.invite_pictures, "{rules:?}");
    let kept = serde_json::json!({ "media_previews": "on", "invite_avatars": "off" });
    assert_eq!(
        media_config_kept(&lab, &app, user, MEDIA_CONFIG_STABLE).await,
        Some(kept.clone())
    );
    assert_eq!(
        media_config_kept(&lab, &app, user, MEDIA_CONFIG_UNSTABLE).await,
        Some(kept)
    );
}

/// A choice another client made (an older one under the proposal's name, a newer one under
/// Matrix 1.20's) counts as made: the choice is not offered again; and a change made here
/// keeps what that client chose for invitations.
#[tokio::test(flavor = "multi_thread")]
async fn a_picture_choice_made_elsewhere_counts() {
    let Some(lab) = lab_url() else { return };
    for (at, kind) in [
        (MEDIA_CONFIG_UNSTABLE, "unstable"),
        (MEDIA_CONFIG_STABLE, "stable"),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let store = StoreConfig {
            base: dir.path().to_str().unwrap().to_owned(),
            key: None,
        };
        let name = format!("xiomara{kind}{}", common::run());
        let xiomara = register(&lab, &name, "xiomara-secret-1").await;
        let (app, _sub, _rooms) = syncing(&store, &lab, &name, "xiomara-secret-1").await;
        let (on_rules, mut rules) = channel::<Option<smaltino_core::PictureRules>>();
        let _rules_sub = app
            .subscribe_picture_rules(Box::new(move |told| on_rules(Some(told))))
            .await
            .unwrap();
        wait_for(&mut rules, "nothing chosen at first", |told| {
            told.filter(|r| !r.media_chosen).map(|_| ())
        })
        .await;
        // Another client chooses "never", and no pictures on invitations.
        let response = reqwest::Client::new()
            .put(format!(
                "{lab}/_matrix/client/v3/user/{}/account_data/{at}",
                xiomara.as_str()
            ))
            .bearer_auth(token(&app))
            .json(&serde_json::json!({ "media_previews": "off", "invite_avatars": "off" }))
            .send()
            .await
            .expect("lab server reachable");
        assert!(
            response.status().is_success(),
            "{kind}: {}",
            response.status()
        );
        let heard = wait_for(&mut rules, "the other client's choice", |told| {
            told.filter(|r| r.media_chosen)
        })
        .await;
        assert_eq!(
            heard,
            smaltino_core::PictureRules {
                media: smaltino_core::ShowMedia::Never,
                invite_pictures: false,
                media_chosen: true,
            },
            "{kind}"
        );
        // Changed here: under both names, what invitations show as that client chose.
        app.set_media_shown(smaltino_core::ShowMedia::Always)
            .await
            .unwrap();
        let kept = serde_json::json!({ "media_previews": "on", "invite_avatars": "off" });
        for name in [MEDIA_CONFIG_STABLE, MEDIA_CONFIG_UNSTABLE] {
            assert_eq!(
                media_config_kept(&lab, &app, xiomara.as_str(), name).await,
                Some(kept.clone()),
                "{kind}: {name}"
            );
        }
    }
}

/// The community rules are agreed to once per account: not by a new account; agreed on one
/// device, known at once on another signed in afterwards (asked of the server, before its sync
/// has brought the account's data), and kept with the account.
#[tokio::test(flavor = "multi_thread")]
async fn the_community_rules_are_agreed_to_once_per_account() {
    let Some(lab) = lab_url() else { return };
    let dir = tempfile::tempdir().unwrap();
    let store = StoreConfig {
        base: dir.path().to_str().unwrap().to_owned(),
        key: None,
    };
    let name = format!("rhea{}", common::run());
    let rhea = register(&lab, &name, "rhea-secret-1").await;
    let (phone, _phone_sub, _phone_rooms) = syncing(&store, &lab, &name, "rhea-secret-1").await;
    assert!(!phone.rules_agreed().await, "a new account has not agreed");
    phone.agree_to_rules().await.unwrap();
    assert!(phone.rules_agreed().await, "agreed, on this device");
    // Another device, just signed in, not syncing.
    let laptop = sign_in(&store, &lab, &name, "rhea-secret-1").await;
    assert!(laptop.rules_agreed().await, "known on another device");
    let kept: serde_json::Value = reqwest::Client::new()
        .get(format!(
            "{lab}/_matrix/client/v3/user/{rhea}/account_data/net.oele.smaltino.rules"
        ))
        .bearer_auth(token(&phone))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(kept["version"], 1);
}

/// The server's room directory leaves out the rooms whose name, topic or address marks them
/// as for adults, until the user asks for those (kept with the account, known on another
/// device). Only where the server lists rooms made by others than its admins: the lab's
/// Synapse does not.
#[tokio::test(flavor = "multi_thread")]
async fn the_room_directory_leaves_out_rooms_marked_as_adult() {
    let Some(lab) = lab_url() else { return };
    let dir = tempfile::tempdir().unwrap();
    let store = StoreConfig {
        base: dir.path().to_str().unwrap().to_owned(),
        key: None,
    };
    let run = common::run();
    // (A name no other test of this program takes: a second one of the same run is refused.)
    let name = format!("imke{run}");
    register(&lab, &name, "imke-secret-1").await;
    let (phone, _phone_sub, _phone_rooms) = syncing(&store, &lab, &name, "imke-secret-1").await;
    let maker = token(&phone);
    for (named, alias) in [
        (format!("Kiln {run} NSFW"), format!("kiln-nsfw-{run}")),
        (format!("Kiln {run} 18+"), format!("kiln-adult-{run}")),
        (format!("Kiln {run} club"), format!("kiln-club-{run}")),
    ] {
        api_create_public_room(&lab, &maker, &named, &alias).await;
    }
    let sought = format!("Kiln {run}");
    let mut listed = Vec::new();
    for _ in 0..20 {
        listed = phone.public_rooms(Some(&sought), None).await.unwrap();
        if !listed.is_empty() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(300)).await;
    }
    if listed.is_empty() {
        eprintln!("this server lists no public rooms made by others than its admins: skipped");
        return;
    }
    let names = |rooms: &[smaltino_core::PublicRoom]| {
        let mut names: Vec<_> = rooms.iter().filter_map(|room| room.name.clone()).collect();
        names.sort();
        names
    };
    assert!(!phone.adult_rooms_shown().await, "left out unless asked");
    assert_eq!(names(&listed), [format!("Kiln {run} club")]);

    phone.set_adult_rooms_shown(true).await.unwrap();
    assert!(phone.adult_rooms_shown().await);
    let all = [
        format!("Kiln {run} 18+"),
        format!("Kiln {run} NSFW"),
        format!("Kiln {run} club"),
    ];
    assert_eq!(
        names(&phone.public_rooms(Some(&sought), None).await.unwrap()),
        all
    );
    // Kept with the account: another device goes by it too.
    let (laptop, _laptop_sub, _laptop_rooms) = syncing(&store, &lab, &name, "imke-secret-1").await;
    let mut shown = false;
    for _ in 0..50 {
        shown = laptop.adult_rooms_shown().await;
        if shown {
            break;
        }
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
    assert!(shown, "the choice known on another device");
    phone.set_adult_rooms_shown(false).await.unwrap();
    assert_eq!(
        names(&phone.public_rooms(Some(&sought), None).await.unwrap()),
        [format!("Kiln {run} club")]
    );
}

/// The theme is the account's: chosen on one device, held on the other, which hears of the
/// change; kept as account data that says what was chosen.
#[tokio::test(flavor = "multi_thread")]
async fn the_theme_is_kept_with_the_account() {
    let Some(lab) = lab_url() else { return };
    let dir = tempfile::tempdir().unwrap();
    let store = StoreConfig {
        base: dir.path().to_str().unwrap().to_owned(),
        key: None,
    };
    let name = format!("tilde{}", common::run());
    register(&lab, &name, "tilde-secret-1").await;
    let (phone, _phone_sub, _phone_rooms) = syncing(&store, &lab, &name, "tilde-secret-1").await;
    let (laptop, _laptop_sub, _laptop_rooms) = syncing(&store, &lab, &name, "tilde-secret-1").await;
    // Nothing kept: smaltino's own, with the gold.
    assert_eq!(laptop.theme_choice().await, ThemeChoice::default());
    let (on_choice, mut choices) = channel::<Option<ThemeChoice>>();
    let _choice_sub = laptop
        .subscribe_theme_choice(Box::new(move |told| on_choice(Some(told))))
        .await
        .unwrap();
    wait_for(&mut choices, "told what is kept", |told| {
        (*told == Some(ThemeChoice::default())).then_some(())
    })
    .await;

    let nord = ThemeChoice {
        theme: "nord".to_owned(),
        accent: "gold".to_owned(),
    };
    phone.set_theme_choice(nord.clone()).await.unwrap();
    assert_eq!(phone.theme_choice().await, nord);
    wait_for(&mut choices, "the laptop told of Nord", |told| {
        (*told == Some(nord.clone())).then_some(())
    })
    .await;
    assert_eq!(laptop.theme_choice().await, nord);

    let teal = ThemeChoice {
        theme: "smaltino".to_owned(),
        accent: "teal".to_owned(),
    };
    laptop.set_theme_choice(teal.clone()).await.unwrap();
    // At the server, as it was chosen.
    let kept: serde_json::Value = reqwest::Client::new()
        .get(format!(
            "{lab}/_matrix/client/v3/user/{}/account_data/net.oele.smaltino.theme",
            laptop.user_id()
        ))
        .bearer_auth(common::token(&laptop))
        .send()
        .await
        .expect("lab server reachable")
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(
        kept,
        serde_json::json!({ "theme": "smaltino", "accent": "teal" })
    );
    // And the phone takes it up.
    for _ in 0..100 {
        if phone.theme_choice().await == teal {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert_eq!(phone.theme_choice().await, teal);
}

/// Now, in milliseconds since the Unix epoch.
fn now_ms() -> u64 {
    u64::try_from(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_millis(),
    )
    .unwrap()
}

/// A room keeps a pack of stickers: one who may change the room adds a picture, anyone in
/// The packs that rooms hold, of those on offer in a room: without the user's own, which
/// is always there.
async fn room_packs(app: &App, room: &str) -> Vec<smaltino_core::ImagePack> {
    let all = app.image_packs(room).await.unwrap();
    assert!(all[0].room_id.is_none() && all[0].may_change, "{all:?}");
    all.into_iter()
        .filter(|pack| pack.room_id.is_some())
        .collect()
}

/// it sends that as a sticker, and whoever likes the pack has it in their other rooms too.
#[tokio::test(flavor = "multi_thread")]
#[allow(clippy::too_many_lines)] // one story, told in order
async fn a_pack_of_stickers_is_filled_used_and_taken_along() {
    let Some(lab) = lab_url() else { return };
    let dir = tempfile::tempdir().unwrap();
    let store = StoreConfig {
        base: dir.path().to_str().unwrap().to_owned(),
        key: None,
    };
    let run = common::run();
    let (abel_name, bente_name) = (format!("abel{run}"), format!("bente{run}"));
    register(&lab, &abel_name, "abel-secret-1").await;
    let bente_id = register(&lab, &bente_name, "bente-secret-1").await;
    let (abel, _abel_sub, _abel_rooms) = syncing(&store, &lab, &abel_name, "abel-secret-1").await;
    let (bente, _bente_sub, mut bente_rooms) =
        syncing(&store, &lab, &bente_name, "bente-secret-1").await;
    let room = abel
        .create_room(Some("Sticker club"), &[bente_id.to_string()], true, None)
        .await
        .unwrap();
    wait_for(&mut bente_rooms, "bente's invitation", |rooms| {
        find(rooms, &room).map(|_| ())
    })
    .await;
    bente.join_room(&room).await.unwrap();
    wait_until_known(&abel, &bente).await;

    // Before there is a pack: one to fill for who made the room, nothing for a guest.
    let packs = room_packs(&abel, &room).await;
    assert_eq!(packs.len(), 1);
    assert!(packs[0].may_change && packs[0].images.is_empty() && packs[0].key.is_empty());
    assert_eq!(packs[0].name, "Sticker club");
    assert_eq!(room_packs(&bente, &room).await, []);

    let name = abel
        .add_to_pack(
            &room,
            "",
            "wave hello.png",
            "image/png",
            PICTURE.to_vec(),
            Some(2),
            Some(2),
            PackUse::Sticker,
        )
        .await
        .unwrap();
    assert_eq!(name, "wave_hello_png");
    assert!(matches!(
        abel.add_to_pack(
            &room,
            "",
            " … ",
            "image/png",
            PICTURE.to_vec(),
            None,
            None,
            PackUse::Both,
        )
        .await,
        Err(smaltino_core::Error::StickerNeedsAName)
    ));
    let packs = room_packs(&bente, &room).await;
    assert_eq!(packs.len(), 1);
    assert!(!packs[0].may_change && !packs[0].everywhere);
    let sticker = packs[0].images[0].clone();
    assert_eq!(sticker.name, "wave_hello_png");
    assert_eq!(sticker.mime.as_deref(), Some("image/png"));
    assert_eq!((sticker.width, sticker.height), (Some(2), Some(2)));
    assert!(sticker.url.starts_with("mxc://"));

    // Sent, it is a picture in the conversation, for both.
    let (on_abel, mut abel_items) = channel::<Vec<TimelineItem>>();
    let _abel_timeline = abel.open_timeline(&room, on_abel).await.unwrap();
    let (on_bente, _bente_items) = channel::<Vec<TimelineItem>>();
    let bente_timeline = bente.open_timeline(&room, on_bente).await.unwrap();
    bente_timeline.send_sticker(sticker.clone()).await.unwrap();
    let source = wait_for(&mut abel_items, "the sticker at abel", |items| {
        items.iter().find_map(|item| match item {
            TimelineItem::Event {
                body:
                    EventBody::Media {
                        media: MediaKind::Image,
                        filename,
                        source,
                        ..
                    },
                ..
            } if filename == "wave_hello_png" => Some(source.clone()),
            _ => None,
        })
    })
    .await;
    assert_eq!(abel.media(&source).await.unwrap(), PICTURE);

    // Bente takes the pack along: it is there in a room of her own, until she lets go.
    let elsewhere = bente
        .create_room(Some("Notes"), &[], false, None)
        .await
        .unwrap();
    let taken_along = |packs: &[smaltino_core::ImagePack]| {
        packs
            .iter()
            .any(|p| p.room_id.as_deref() == Some(room.as_str()) && p.everywhere)
    };
    assert!(!taken_along(&room_packs(&bente, &elsewhere).await));
    // Switching it on is done once this device knows of it, so it is there at once.
    bente.set_pack_everywhere(&room, "", true).await.unwrap();
    assert!(taken_along(&room_packs(&bente, &elsewhere).await));
    assert!(room_packs(&bente, &room).await[0].everywhere);
    bente.set_pack_everywhere(&room, "", false).await.unwrap();
    assert!(!taken_along(&room_packs(&bente, &elsewhere).await));

    // Only who may change the room takes a picture out; then the pack is empty again.
    assert!(bente.remove_from_pack(&room, "", &name).await.is_err());
    abel.remove_from_pack(&room, "", &name).await.unwrap();
    assert_eq!(room_packs(&abel, &room).await[0].images, []);
    assert_eq!(room_packs(&bente, &room).await, []);
}

/// What the server keeps of a pack under one of its two names, asked over the plain API.
async fn pack_state(lab: &str, app: &App, room: &str, kind: &str, key: &str) -> serde_json::Value {
    reqwest::Client::new()
        .get(format!(
            "{lab}/_matrix/client/v3/rooms/{room}/state/{kind}/{key}"
        ))
        .bearer_auth(token(app))
        .send()
        .await
        .expect("lab server reachable")
        .json()
        .await
        .expect("a JSON response")
}

/// A room's packs are its keepers' to make, before there is a picture, to describe and to
/// delete; the others in the room see what is in them, and can do none of that.
#[tokio::test(flavor = "multi_thread")]
#[allow(clippy::too_many_lines)] // one story, told in order
async fn a_rooms_packs_are_made_described_and_deleted_by_its_keepers() {
    use smaltino_core::{Error, PackDetails};
    let Some(lab) = lab_url() else { return };
    let dir = tempfile::tempdir().unwrap();
    let store = StoreConfig {
        base: dir.path().to_str().unwrap().to_owned(),
        key: None,
    };
    let run = common::run();
    let (keeper_name, guest_name) = (format!("packkeeper{run}"), format!("packguest{run}"));
    register(&lab, &keeper_name, "keeper-secret-1").await;
    let guest_id = register(&lab, &guest_name, "guest-secret-1").await;
    let (keeper, _keeper_sub, _keeper_rooms) =
        syncing(&store, &lab, &keeper_name, "keeper-secret-1").await;
    let (guest, _guest_sub, mut guest_rooms) =
        syncing(&store, &lab, &guest_name, "guest-secret-1").await;
    let room = keeper
        .create_room(Some("Glaze club"), &[guest_id.to_string()], true, None)
        .await
        .unwrap();
    wait_for(&mut guest_rooms, "the invitation", |rooms| {
        find(rooms, &room).map(|_| ())
    })
    .await;
    guest.join_room(&room).await.unwrap();
    let elsewhere = guest
        .create_room(Some("Notes"), &[], false, None)
        .await
        .unwrap();

    // Two packs with nothing in them: there for who may fill them, and for no one else.
    let glazes = PackDetails {
        name: "Glazes".to_owned(),
        attribution: Some("drawn by the club".to_owned()),
        usage: PackUse::Emoji,
        picture: None,
    };
    let held = keeper.room_packs(&room).await.unwrap();
    assert!(held.may_change && held.packs.is_empty(), "{held:?}");
    let key = keeper.make_pack(&room, glazes.clone()).await.unwrap();
    let bowls = PackDetails {
        name: "Bowls".to_owned(),
        attribution: None,
        usage: PackUse::Sticker,
        picture: None,
    };
    let other = keeper.make_pack(&room, bowls).await.unwrap();
    assert_ne!(key, other);
    let held = keeper.room_packs(&room).await.unwrap().packs;
    let mut said: Vec<_> = held.iter().map(|p| (p.name.as_str(), p.usage)).collect();
    said.sort_unstable_by_key(|(name, _)| *name);
    assert_eq!(
        said,
        [("Bowls", PackUse::Sticker), ("Glazes", PackUse::Emoji)]
    );
    let seen = guest.room_packs(&room).await.unwrap();
    assert!(!seen.may_change && seen.packs.is_empty(), "{seen:?}");

    // Not the guest's to make, describe, picture or delete.
    for refused in [
        guest.make_pack(&room, glazes.clone()).await.map(|_| ()),
        guest.change_pack(&room, &key, glazes.clone()).await,
        guest
            .upload_pack_picture(&room, PICTURE.to_vec())
            .await
            .map(|_| ()),
        guest
            .fill_pack(
                &room,
                &key,
                "ash",
                "image/png",
                PICTURE.to_vec(),
                None,
                None,
            )
            .await
            .map(|_| ()),
        guest.delete_pack(&room, &key).await,
    ] {
        assert!(
            matches!(refused, Err(Error::CannotChangePacks)),
            "{refused:?}"
        );
    }

    // Two pictures in the first: emoji, as the pack is for emoji. Files of one name both stay.
    for called in ["celadon", "celadon_2"] {
        let name = keeper
            .fill_pack(
                &room,
                &key,
                "celadon",
                "image/png",
                PICTURE.to_vec(),
                Some(2),
                Some(2),
            )
            .await
            .unwrap();
        assert_eq!(name, called);
    }
    let offered = async |stickers: bool, room: String| {
        let packs = if stickers {
            guest.image_packs(&room).await
        } else {
            guest.emoticon_packs(&room).await
        };
        packs
            .unwrap()
            .iter()
            .any(|p| p.images.iter().any(|image| image.name == "celadon"))
    };
    assert!(offered(false, room.clone()).await);
    assert!(!offered(true, room.clone()).await);

    // Described anew, with a picture of its own and for stickers too: its emoji stays.
    let picture = keeper
        .upload_pack_picture(&room, PICTURE.to_vec())
        .await
        .unwrap();
    assert!(matches!(
        keeper.upload_pack_picture(&room, b"<svg/>".to_vec()).await,
        Err(Error::BadEmojiZip)
    ));
    let changed = PackDetails {
        name: "Glazes, all of them".to_owned(),
        attribution: Some("drawn by Ada".to_owned()),
        usage: PackUse::Both,
        picture: Some(picture.clone()),
    };
    keeper.change_pack(&room, &key, changed).await.unwrap();
    let too_long = PackDetails {
        name: "x".repeat(81),
        ..glazes.clone()
    };
    assert!(matches!(
        keeper.change_pack(&room, &key, too_long).await,
        Err(Error::BadPackDetails)
    ));
    let seen = guest.room_packs(&room).await.unwrap().packs;
    assert_eq!(seen.len(), 1, "{seen:?}");
    assert_eq!(seen[0].name, "Glazes, all of them");
    assert_eq!(seen[0].attribution.as_deref(), Some("drawn by Ada"));
    assert_eq!(seen[0].picture.as_deref(), Some(picture.as_str()));
    assert_eq!(seen[0].images[0].name, "celadon");
    assert!(offered(false, room.clone()).await);
    assert!(offered(true, room.clone()).await);

    // The guest takes it along, and the keeper too; deleted, it is nowhere any more.
    for app in [&guest, &keeper] {
        app.set_pack_everywhere(&room, &key, true).await.unwrap();
    }
    assert!(offered(false, elsewhere.clone()).await);
    keeper.delete_pack(&room, &key).await.unwrap();
    assert!(!offered(false, room.clone()).await);
    assert!(!offered(false, elsewhere.clone()).await);
    let left = keeper.room_packs(&room).await.unwrap().packs;
    assert_eq!(left.len(), 1, "{left:?}");
    assert_eq!(left[0].key, other);
    let kept = keeper
        .client()
        .account()
        .account_data_raw("m.image_pack.rooms".into())
        .await
        .unwrap()
        .unwrap();
    assert!(!kept.json().get().contains(&key), "{}", kept.json());
    let gone = [
        keeper.delete_pack(&room, &key).await,
        keeper.change_pack(&room, &key, glazes).await,
        keeper
            .add_to_pack(
                &room,
                &key,
                "late",
                "image/png",
                PICTURE.to_vec(),
                None,
                None,
                PackUse::Both,
            )
            .await
            .map(|_| ()),
    ];
    for refused in gone {
        assert!(matches!(refused, Err(Error::NoSuchPack)), "{refused:?}");
    }

    // One that another client left under both names goes under both.
    let id = <&matrix_sdk::ruma::RoomId>::try_from(room.as_str()).unwrap();
    let at_keeper = keeper.client().get_room(id).unwrap();
    for kind in ["im.ponies.room_emotes", "m.room.image_pack"] {
        let content = serde_json::json!({"images": {"old": {"url": picture}}});
        at_keeper
            .send_state_event_raw(kind, "old", content)
            .await
            .unwrap();
    }
    keeper.delete_pack(&room, "old").await.unwrap();
    for kind in ["im.ponies.room_emotes", "m.room.image_pack"] {
        assert_eq!(
            pack_state(&lab, &keeper, &room, kind, "old").await,
            serde_json::json!({})
        );
    }

    // The first pack, deleted, is made again by the next picture for it.
    for name in ["first", "again"] {
        keeper
            .add_to_pack(
                &room,
                "",
                name,
                "image/png",
                PICTURE.to_vec(),
                None,
                None,
                PackUse::Both,
            )
            .await
            .unwrap();
        let seen = guest.room_packs(&room).await.unwrap().packs;
        assert_eq!(seen.len(), 1, "{seen:?}");
        assert_eq!(seen[0].images.len(), 1, "{seen:?}");
        assert_eq!(seen[0].images[0].name, name);
        keeper.delete_pack(&room, "").await.unwrap();
        assert_eq!(guest.room_packs(&room).await.unwrap().packs, []);
    }
}

/// The packs behind a link to a room are looked at without joining anything; they are added
/// once the user is in the room, and not before.
#[tokio::test(flavor = "multi_thread")]
#[allow(clippy::too_many_lines)] // one story, told in order
async fn packs_behind_a_link_are_looked_at_first_and_added_in_a_room_that_was_joined() {
    use smaltino_core::{Access, Error};
    let Some(lab) = lab_url() else { return };
    let dir = tempfile::tempdir().unwrap();
    let store = StoreConfig {
        base: dir.path().to_str().unwrap().to_owned(),
        key: None,
    };
    let run = common::run();
    let (keeper_name, finder_name) = (format!("linkkeeper{run}"), format!("linkfinder{run}"));
    let keeper_id = register(&lab, &keeper_name, "keeper-secret-1").await;
    register(&lab, &finder_name, "finder-secret-1").await;
    let keeper_token = api_login(&lab, &keeper_name, "keeper-secret-1").await;
    let alias = format!("glaze-shelf-{run}");
    let room = api_create_public_room(&lab, &keeper_token, "Glaze shelf", &alias).await;
    let (keeper, _keeper_sub, mut keeper_rooms) =
        syncing(&store, &lab, &keeper_name, "keeper-secret-1").await;
    let (finder, _finder_sub, _finder_rooms) =
        syncing(&store, &lab, &finder_name, "finder-secret-1").await;
    wait_for(&mut keeper_rooms, "the room at its keeper", |rooms| {
        find(rooms, &room).map(|_| ())
    })
    .await;
    keeper
        .add_to_pack(
            &room,
            "",
            "celadon",
            "image/png",
            PICTURE.to_vec(),
            Some(2),
            Some(2),
            PackUse::Both,
        )
        .await
        .unwrap();
    let home = finder
        .create_room(Some("Notes"), &[], false, None)
        .await
        .unwrap();
    let offered = async || {
        let packs = finder.emoticon_packs(&home).await.unwrap();
        packs
            .iter()
            .any(|p| p.images.iter().any(|image| image.name == "celadon"))
    };

    // From outside: the room is shown, its packs are not, and nothing is joined.
    let link = keeper.room_link(&room).await.unwrap();
    let address = format!("#{alias}:{}", keeper_id.server_name());
    for by in [link.as_str(), address.as_str()] {
        let seen = finder.packs_behind(by).await.unwrap();
        assert_eq!(seen.room.id, room);
        assert_eq!(seen.room.name.as_deref(), Some("Glaze shelf"));
        assert_eq!(seen.room.access, Access::Open);
        assert!(!seen.room.joined);
        assert!(seen.address.is_some());
        assert_eq!(seen.packs, None, "not told to those outside");
    }
    let everything = [String::new()];
    assert!(matches!(
        finder.add_packs(&room, &everything).await,
        Err(Error::NotInRoom)
    ));

    // Where anyone may read the room, its packs are shown before it is joined.
    keeper.set_history(&room, History::Anyone).await.unwrap();
    let seen = finder.packs_behind(&link).await.unwrap();
    let packs = seen.packs.expect("told to anyone");
    assert_eq!(packs.len(), 1, "{packs:?}");
    assert_eq!(packs[0].images[0].name, "celadon");
    assert!(!packs[0].may_change && !packs[0].everywhere);
    let id = <&matrix_sdk::ruma::RoomId>::try_from(room.as_str()).unwrap();
    assert!(
        finder
            .client()
            .get_room(id)
            .is_none_or(|known| { known.state() != matrix_sdk::RoomState::Joined })
    );
    assert!(!offered().await);

    // Joined, as its own step, and only then added: only what the room holds.
    let joined = finder.join(&seen.address.unwrap()).await.unwrap();
    assert_eq!(joined, room);
    assert!(!offered().await, "joining adds nothing");
    let nothing: [String; 0] = [];
    for keys in [&nothing[..], &[String::new(), "nope".to_owned()]] {
        assert!(matches!(
            finder.add_packs(&room, keys).await,
            Err(Error::NoSuchPack)
        ));
    }
    assert!(!offered().await);
    finder.add_packs(&room, &everything).await.unwrap();
    assert!(offered().await);
    let seen = finder.packs_behind(&link).await.unwrap();
    assert!(seen.room.joined && seen.address.is_none());
    assert!(seen.packs.unwrap()[0].everywhere);

    // What is no link to a room is said to be none.
    for other in [
        format!("https://matrix.to/#/{keeper_id}"),
        "https://example.org/".to_owned(),
        "glazes".to_owned(),
        String::new(),
    ] {
        assert!(matches!(
            finder.packs_behind(&other).await,
            Err(Error::NotARoomAddress(_))
        ));
    }

    // A room for those invited says so, and tells nothing of its packs.
    let closed = keeper
        .create_room(Some("Back room"), &[], false, None)
        .await
        .unwrap();
    let link = keeper.room_link(&closed).await.unwrap();
    if let Ok(seen) = finder.packs_behind(&link).await {
        assert_eq!(seen.packs, None);
        assert!(!seen.room.joined);
    }
}

/// Preview and confirmation use current permissions and names. Other members can
/// immediately use the pictures in the new pack, including the original animated GIF.
#[tokio::test(flavor = "multi_thread")]
async fn emoji_zip_creates_a_new_room_pack_after_confirmation() {
    use base64::{Engine as _, engine::general_purpose::STANDARD};
    let Some(lab) = lab_url() else { return };
    let dir = tempfile::tempdir().unwrap();
    let store = StoreConfig {
        base: dir.path().to_str().unwrap().to_owned(),
        key: None,
    };
    let run = common::run();
    let (anna, ben) = (format!("anna{run}"), format!("ben{run}"));
    register(&lab, &anna, "anna-secret-1").await;
    let ben_id = register(&lab, &ben, "ben-secret-1").await;
    let (owner, _a, _rooms) = syncing(&store, &lab, &anna, "anna-secret-1").await;
    let (member, _b, mut rooms) = syncing(&store, &lab, &ben, "ben-secret-1").await;
    let room = owner
        .create_room(Some("Emoji club"), &[ben_id.to_string()], true, None)
        .await
        .unwrap();
    // The creator can open Add emoji before sync has delivered the room state.
    let writable = room_packs(&owner, &room).await;
    assert_eq!(writable.len(), 1);
    assert!(writable[0].may_change && writable[0].images.is_empty());
    assert_eq!(writable[0].room_id.as_deref(), Some(room.as_str()));
    assert_eq!(owner.room_packs(&room).await.unwrap().packs, []);
    wait_for(&mut rooms, "invitation", |rooms| {
        find(rooms, &room).map(|_| ())
    })
    .await;
    member.join_room(&room).await.unwrap();
    wait_until_known(&owner, &member).await;

    let zip = include_bytes!("../../../tests/fixtures/emoji.zip");
    let preview = owner.preview_emoji_zip(&room, zip).await.unwrap();
    let names = preview
        .images
        .iter()
        .map(|image| image.name.clone())
        .collect::<Vec<_>>();
    assert_eq!(names, ["wave", "party-cat"]);
    assert_eq!(preview.skipped, 1);
    assert!(matches!(
        member.import_emoji_zip(&room, "Slack", zip, &names).await,
        Err(Error::CannotAddEmoji)
    ));
    assert!(
        owner
            .import_emoji_zip(&room, "  ", zip, &names)
            .await
            .is_err()
    );
    assert!(
        owner
            .import_emoji_zip(&room, &"🐱".repeat(81), zip, &names)
            .await
            .is_err()
    );
    assert_eq!(member.emoticon_packs(&room).await.unwrap(), []);

    assert_eq!(
        owner
            .import_emoji_zip(&room, " Slack ", zip, &names)
            .await
            .unwrap(),
        2
    );
    assert!(matches!(
        owner.import_emoji_zip(&room, "Again", zip, &names).await,
        Err(Error::EmojiPreviewChanged)
    ));
    let next = owner.preview_emoji_zip(&room, zip).await.unwrap();
    assert_eq!(next.images[0].name, "wave_2");
    assert_eq!(next.images[1].name, "party-cat_2");
    let packs = member.emoticon_packs(&room).await.unwrap();
    assert_eq!(packs.len(), 1);
    assert_eq!(packs[0].name, "Slack");
    assert_ne!(packs[0].key, "");
    // Room info lists the new emoji-only pack. The sticker picker still excludes it.
    assert_eq!(member.room_packs(&room).await.unwrap().packs, packs);
    assert!(!packs[0].may_change);
    assert!(owner.room_packs(&room).await.unwrap().packs[0].may_change);
    assert_eq!(room_packs(&member, &room).await, []);
    for image in &preview.images {
        let stored = packs[0]
            .images
            .iter()
            .find(|p| p.name == image.name)
            .unwrap();
        assert_eq!(stored.mime.as_deref(), Some(image.mime.as_str()));
        let source = serde_json::json!({"url": stored.url}).to_string();
        assert_eq!(
            member.media(&source).await.unwrap(),
            STANDARD.decode(&image.base64).unwrap()
        );
    }
}

/// A pack from another app can give its pictures human names in manifests
/// written after the pictures. Approving the archive filenames no longer suffices.
#[tokio::test(flavor = "multi_thread")]
async fn emoji_zip_imports_names_from_pack_manifests() {
    use std::io::{Cursor, Write as _};

    use base64::{Engine as _, engine::general_purpose::STANDARD};
    use zip::{ZipWriter, write::SimpleFileOptions};

    const STICKER: &[u8] = include_bytes!("../../../tests/fixtures/sticker.png");
    let Some(lab) = lab_url() else { return };
    let dir = tempfile::tempdir().unwrap();
    let store = StoreConfig {
        base: dir.path().to_str().unwrap().to_owned(),
        key: None,
    };
    let run = common::run();
    let (anna, ben) = (format!("manifestowner{run}"), format!("manifestguest{run}"));
    register(&lab, &anna, "anna-secret-1").await;
    let ben_id = register(&lab, &ben, "ben-secret-1").await;
    let (owner, _a, _rooms) = syncing(&store, &lab, &anna, "anna-secret-1").await;
    let (member, _b, mut rooms) = syncing(&store, &lab, &ben, "ben-secret-1").await;
    let room = owner
        .create_room(Some("Pottery"), &[ben_id.to_string()], false, None)
        .await
        .unwrap();
    wait_for(&mut rooms, "invitation", |rooms| {
        find(rooms, &room)
            .filter(|r| r.membership == Membership::Invited)
            .map(|_| ())
    })
    .await;
    member.join_room(&room).await.unwrap();
    wait_for(&mut rooms, "joined", |rooms| {
        find(rooms, &room)
            .filter(|r| r.membership == Membership::Joined)
            .map(|_| ())
    })
    .await;

    let files: [(&str, &[u8]); 4] = [
        ("images/79fe.png", PICTURE),
        ("18bc.png", STICKER),
        ("pack.json", br#"{"files":{"blue_cup":"images/79fe.png"}}"#),
        (
            "meta.json",
            br#"{"emojis":[{"fileName":"18bc.png","downloaded":true,"emoji":{"name":"clay-cat"}}]}"#,
        ),
    ];
    let mut archive = ZipWriter::new(Cursor::new(Vec::new()));
    for (path, data) in files {
        archive
            .start_file(path, SimpleFileOptions::default())
            .unwrap();
        archive.write_all(data).unwrap();
    }
    let bytes = archive.finish().unwrap().into_inner();
    let preview = owner.preview_emoji_zip(&room, &bytes).await.unwrap();
    assert_eq!(preview.skipped, 0);
    assert_eq!(preview.images.len(), 2);
    let names = preview
        .images
        .iter()
        .map(|image| image.name.clone())
        .collect::<Vec<_>>();
    assert_eq!(names, ["blue_cup", "clay-cat"]);
    let old = ["79fe".to_owned(), "18bc".to_owned()];
    assert!(matches!(
        owner.import_emoji_zip(&room, "Kiln", &bytes, &old).await,
        Err(Error::EmojiPreviewChanged)
    ));
    assert_eq!(member.room_packs(&room).await.unwrap().packs, []);
    assert_eq!(
        owner
            .import_emoji_zip(&room, "Kiln", &bytes, &names)
            .await
            .unwrap(),
        2
    );
    let packs = member.room_packs(&room).await.unwrap().packs;
    assert_eq!(packs.len(), 1);
    let pack = &packs[0];
    assert_eq!(pack.name, "Kiln");
    assert!(!pack.may_change);
    assert_eq!(pack.images.len(), 2);
    for (shown, original) in preview.images.iter().zip([PICTURE, STICKER]) {
        assert_eq!(STANDARD.decode(&shown.base64).unwrap(), original);
        let saved = pack.images.iter().find(|p| p.name == shown.name).unwrap();
        let source = serde_json::json!({"url": saved.url}).to_string();
        assert_eq!(member.media(&source).await.unwrap(), original);
    }
    member.pause().await.unwrap();
    owner.pause().await.unwrap();
}

/// The parental lock also covers exports of an allowed room and the user's own pack.
async fn check_locked_pack_export(member: &App, room: &str, key: &str) {
    member.set_parental_code("24680").await.unwrap();
    member
        .set_parental(true, vec![room.to_owned()], vec![])
        .await
        .unwrap();
    assert!(member.lock_parental().locked);
    assert!(matches!(
        member.export_emoji_zip(Some(room), key).await,
        Err(Error::ParentalControl)
    ));
    assert!(matches!(
        member.export_emoji_zip(None, "").await,
        Err(Error::ParentalControl)
    ));
    assert!(!member.unlock_parental("24680").unwrap().locked);
    assert!(
        member
            .export_emoji_zip(Some(room), "missing")
            .await
            .is_err()
    );
    assert!(member.export_emoji_zip(None, key).await.is_err());
}

/// A member can take the room's pack without permission to edit it. A personal
/// pack using one of the same pictures stays separate, even when both are available.
#[tokio::test(flavor = "multi_thread")]
async fn emoji_zip_exports_only_the_selected_pack_for_a_joined_member() {
    let Some(lab) = lab_url() else { return };
    let proxy = Proxy::start(&lab);
    let dir = tempfile::tempdir().unwrap();
    let store = StoreConfig {
        base: dir.path().to_str().unwrap().to_owned(),
        key: None,
    };
    let run = common::run();
    let (anna, ben) = (format!("zipowner{run}"), format!("zipmember{run}"));
    register(&lab, &anna, "anna-secret-1").await;
    let ben_id = register(&lab, &ben, "ben-secret-1").await;
    let (owner, _a, _rooms) = syncing(&store, &lab, &anna, "anna-secret-1").await;
    let (member, _b, mut rooms) = syncing(&store, proxy.url(), &ben, "ben-secret-1").await;
    let room = owner
        .create_room(Some("Emoji club"), &[ben_id.to_string()], true, None)
        .await
        .unwrap();
    wait_for(&mut rooms, "invitation", |rooms| {
        find(rooms, &room).map(|_| ())
    })
    .await;
    member.join_room(&room).await.unwrap();
    wait_until_known(&owner, &member).await;

    let zip = include_bytes!("../../../tests/fixtures/emoji.zip");
    let mut original = owner.preview_emoji_zip(&room, zip).await.unwrap();
    let names = ["wave".to_owned(), "party-cat".to_owned()];
    assert_eq!(
        owner
            .import_emoji_zip(&room, "Club", zip, &names)
            .await
            .unwrap(),
        2
    );
    let packs = member.room_packs(&room).await.unwrap().packs;
    assert_eq!(packs.len(), 1);
    let pack = &packs[0];
    assert!(!pack.may_change);
    let key = pack.key.as_str();
    assert_ne!(key, "");
    let mut wave = pack
        .images
        .iter()
        .find(|p| p.name == "wave")
        .unwrap()
        .clone();
    wave.name = "mine".to_owned();
    member
        .put_in_own_pack(vec![wave], None, PackUse::Emoji)
        .await
        .unwrap();

    // Do this before either export can fill a media cache. The same proxy must
    // see the requests once the parent opens the settings again.
    let downloads = serde_json::json!({"path": "/download/"});
    check_locked_pack_export(&member, &room, key).await;
    assert_eq!(proxy.log(&downloads).await.len(), 0);

    // In a fresh room the preview does not have to rename anything. Compare
    // names, MIME types and the complete encoded bytes, including the animated GIF.
    let target = owner
        .create_room(Some("New club"), &[], false, None)
        .await
        .unwrap();
    let shared = member.export_emoji_zip(Some(&room), key).await.unwrap();
    assert!(proxy.log(&downloads).await.len() >= 2);
    let mut copy = owner.preview_emoji_zip(&target, &shared).await.unwrap();
    assert_eq!(copy.skipped, 0);
    original.images.sort_by(|a, b| a.name.cmp(&b.name));
    copy.images.sort_by(|a, b| a.name.cmp(&b.name));
    assert_eq!(copy.images, original.images);
    let personal = member.export_emoji_zip(None, "").await.unwrap();
    let own = owner.preview_emoji_zip(&target, &personal).await.unwrap();
    let mut expected = original
        .images
        .into_iter()
        .find(|p| p.name == "wave")
        .unwrap();
    expected.name = "mine".to_owned();
    assert_eq!(own.skipped, 0);
    assert_eq!(own.images, [expected]);
    assert_eq!(member.room_packs(&room).await.unwrap().packs, packs);

    member.leave_room(&room).await.unwrap();
    wait_for(&mut rooms, "the room left", |rooms| {
        find(rooms, &room).is_none().then_some(())
    })
    .await;
    assert!(member.export_emoji_zip(Some(&room), key).await.is_err());
    member.pause().await.unwrap();
    owner.pause().await.unwrap();
}

/// Two selected files suggest the same name. A room change after preview makes
/// both names stale. No picture may be uploaded until the new list is approved.
#[tokio::test(flavor = "multi_thread")]
async fn emoji_files_import_only_the_names_confirmed_for_the_room() {
    let Some(lab) = lab_url() else { return };
    let proxy = Proxy::start(&lab);
    let dir = tempfile::tempdir().unwrap();
    let store = StoreConfig {
        base: dir.path().to_str().unwrap().to_owned(),
        key: None,
    };
    let run = common::run();
    let (anna, ben) = (format!("looseowner{run}"), format!("looseguest{run}"));
    register(&lab, &anna, "anna-secret-1").await;
    let ben_id = register(&lab, &ben, "ben-secret-1").await;
    let (owner, _a, _rooms) = syncing(&store, proxy.url(), &anna, "anna-secret-1").await;
    let (member, _b, mut rooms) = syncing(&store, proxy.url(), &ben, "ben-secret-1").await;
    let room = owner
        .create_room(Some("Pottery"), &[ben_id.to_string()], false, None)
        .await
        .unwrap();
    wait_for(&mut rooms, "invitation", |rooms| {
        find(rooms, &room)
            .filter(|r| r.membership == Membership::Invited)
            .map(|_| ())
    })
    .await;
    member.join_room(&room).await.unwrap();
    wait_for(&mut rooms, "joined", |rooms| {
        find(rooms, &room)
            .filter(|r| r.membership == Membership::Joined)
            .map(|_| ())
    })
    .await;

    check_emoji_files_in_room(&owner, &member, &room, &proxy).await;
    member.pause().await.unwrap();
    owner.pause().await.unwrap();
}

async fn check_emoji_files_in_room(owner: &App, member: &App, room: &str, proxy: &Proxy) {
    use base64::{Engine as _, engine::general_purpose::STANDARD};
    use smaltino_core::EmojiFile;

    const STICKER: &[u8] = include_bytes!("../../../tests/fixtures/sticker.png");
    let files = [
        ("blue cup.png", PICTURE),
        ("broken.png", b"not a picture"),
        ("blue_cup.png", STICKER),
    ]
    .into_iter()
    .map(|(name, bytes)| EmojiFile {
        name: name.to_owned(),
        bytes: bytes.to_vec(),
    })
    .collect::<Vec<_>>();
    let uploads = serde_json::json!({"path": "/media/.*upload"});
    let show = || owner.preview_emoji_files(room, files.clone());
    let first = show().await.unwrap();
    let old = first.images.into_iter().map(|p| p.name).collect::<Vec<_>>();
    assert_eq!(old, ["blue_cup", "blue_cup_2"]);
    assert!(matches!(
        member.preview_emoji_files(room, files.clone()).await,
        Err(Error::CannotAddEmoji)
    ));
    assert!(matches!(
        member
            .import_emoji_files(room, "Kiln", files.clone(), &old)
            .await,
        Err(Error::CannotAddEmoji)
    ));
    assert_eq!(proxy.log(&uploads).await.len(), 0);

    // The single upload before confirmation belongs to the existing pack.
    owner
        .add_to_pack(
            room,
            "",
            "blue_cup",
            "image/png",
            PICTURE.to_vec(),
            None,
            None,
            PackUse::Emoji,
        )
        .await
        .unwrap();
    assert!(matches!(
        owner
            .import_emoji_files(room, "Kiln", files.clone(), &old)
            .await,
        Err(Error::EmojiPreviewChanged)
    ));
    let preview = show().await.unwrap();
    assert_eq!(preview.skipped, 1);
    let names: Vec<_> = preview.images.iter().map(|p| p.name.clone()).collect();
    assert_eq!(names, ["blue_cup_2", "blue_cup_3"]);
    let reversed = [names[1].clone(), names[0].clone()];
    assert!(matches!(
        owner
            .import_emoji_files(room, "Kiln", files.clone(), &reversed)
            .await,
        Err(Error::EmojiPreviewChanged)
    ));
    assert_eq!(proxy.log(&uploads).await.len(), 1);
    let before = member.room_packs(room).await.unwrap().packs;
    assert_eq!(before.len(), 1);
    assert_eq!(before[0].key, "");
    assert_eq!(before[0].images.len(), 1);
    assert_eq!(before[0].images[0].name, "blue_cup");

    assert_eq!(
        owner
            .import_emoji_files(room, " Kiln ", files, &names)
            .await
            .unwrap(),
        2
    );
    assert_eq!(proxy.log(&uploads).await.len(), 3);
    let packs = member.room_packs(room).await.unwrap().packs;
    assert_eq!(packs.len(), 2);
    let existing = packs.iter().find(|pack| pack.key.is_empty()).unwrap();
    assert_eq!(existing.images, before[0].images);
    let pack = packs.iter().find(|pack| pack.name == "Kiln").unwrap();
    assert_ne!(pack.key, "");
    assert!(!pack.may_change);
    assert_eq!(pack.images.len(), 2);
    assert_eq!(room_packs(member, room).await, []);
    for (shown, original) in preview.images.iter().zip([PICTURE, STICKER]) {
        assert_eq!(STANDARD.decode(&shown.base64).unwrap(), original);
        let saved = pack.images.iter().find(|p| p.name == shown.name).unwrap();
        assert_eq!(saved.mime.as_deref(), Some("image/png"));
        let source = serde_json::json!({"url": saved.url}).to_string();
        assert_eq!(member.media(&source).await.unwrap(), original);
    }
}

/// A picture in a room's pack is an emoji of the room's own: written as `:name:`, it
/// arrives as that picture (with the name in the plain text), and a reaction with it is
/// that picture too. A name that is no emoji stays as written.
#[tokio::test(flavor = "multi_thread")]
#[allow(clippy::too_many_lines)] // one story, told in order
async fn emoji_of_a_rooms_own_are_written_and_reacted_with() {
    let Some(lab) = lab_url() else { return };
    let dir = tempfile::tempdir().unwrap();
    let store = StoreConfig {
        base: dir.path().to_str().unwrap().to_owned(),
        key: None,
    };
    let run = common::run();
    let (hilde_name, ivo_name) = (format!("hilde{run}"), format!("ivo{run}"));
    register(&lab, &hilde_name, "hilde-secret-1").await;
    let ivo_id = register(&lab, &ivo_name, "ivo-secret-1").await;
    let (hilde, _hilde_sub, _hilde_rooms) =
        syncing(&store, &lab, &hilde_name, "hilde-secret-1").await;
    let (ivo, _ivo_sub, mut ivo_rooms) = syncing(&store, &lab, &ivo_name, "ivo-secret-1").await;
    let room = hilde
        .create_room(Some("Emoji club"), &[ivo_id.to_string()], true, None)
        .await
        .unwrap();
    wait_for(&mut ivo_rooms, "ivo's invitation", |rooms| {
        find(rooms, &room).map(|_| ())
    })
    .await;
    ivo.join_room(&room).await.unwrap();
    wait_until_known(&hilde, &ivo).await;
    hilde
        .add_to_pack(
            &room,
            "",
            "blobcat",
            "image/png",
            PICTURE.to_vec(),
            Some(2),
            Some(2),
            PackUse::Emoji,
        )
        .await
        .unwrap();
    // An emoji only: not among the stickers.
    assert!(
        ivo.image_packs(&room)
            .await
            .unwrap()
            .iter()
            .all(|pack| pack.images.iter().all(|image| image.name != "blobcat"))
    );
    let packs = ivo.emoticon_packs(&room).await.unwrap();
    let blobcat = packs
        .iter()
        .flat_map(|pack| &pack.images)
        .find(|image| image.name == "blobcat")
        .cloned()
        .unwrap_or_else(|| panic!("no blobcat among {packs:?}"));
    // The room's info lists the packs the room holds, with all their pictures, emoji and
    // stickers alike; only who may change the room may change them. A room that holds
    // none lists none.
    hilde
        .add_to_pack(
            &room,
            "",
            "wave",
            "image/png",
            PICTURE.to_vec(),
            Some(2),
            Some(2),
            PackUse::Sticker,
        )
        .await
        .unwrap();
    let held = ivo.room_packs(&room).await.unwrap().packs;
    assert_eq!(held.len(), 1, "{held:?}");
    assert_eq!(held[0].name, "Emoji club");
    assert!(!held[0].may_change && !held[0].everywhere);
    let mut names: Vec<&str> = held[0].images.iter().map(|i| i.name.as_str()).collect();
    names.sort_unstable();
    assert_eq!(names, ["blobcat", "wave"]);
    assert!(hilde.room_packs(&room).await.unwrap().packs[0].may_change);
    let bare = ivo
        .create_room(Some("Bare"), &[], false, None)
        .await
        .unwrap();
    assert_eq!(ivo.room_packs(&bare).await.unwrap().packs, []);

    let (on_hilde, mut hilde_items) = channel::<Vec<TimelineItem>>();
    let hilde_timeline = hilde.open_timeline(&room, on_hilde).await.unwrap();
    let (on_ivo, mut ivo_items) = channel::<Vec<TimelineItem>>();
    let ivo_timeline = ivo.open_timeline(&room, on_ivo).await.unwrap();
    let said = "look :blobcat: and :nope:";
    ivo_timeline.send_text(said).await.unwrap();
    let html = wait_for(&mut hilde_items, "ivo's emoji at hilde", |items| {
        items.iter().find_map(|item| match item {
            TimelineItem::Event {
                body: EventBody::Text { text, html },
                ..
            } if text == said => html.clone(),
            _ => None,
        })
    })
    .await;
    assert_eq!(
        html,
        format!(
            r#"look <img data-mx-emoticon="" data-mxc="{}" alt=":blobcat:" title=":blobcat:"> and :nope:"#,
            blobcat.url
        )
    );

    // The picture identifies the reaction. Its name travels alongside the annotation.
    let (at_hilde, target) = wait_for(&mut hilde_items, "ivo's message sent", |items| {
        Some((sent_message(items, said)?, event_id_of(items, said)?))
    })
    .await;
    hilde_timeline
        .toggle_custom_reaction(&at_hilde, &blobcat.url, &blobcat.name)
        .await
        .unwrap();
    wait_for(&mut ivo_items, "hilde's reaction at ivo", |items| {
        (reaction(items, said, &blobcat.url) == Some((1, false))).then_some(())
    })
    .await;
    let reader = token(&ivo);
    let custom = in_history(&lab, &reader, &room, "the picture reaction", |event| {
        event["type"] == "m.reaction"
    })
    .await;
    let reaction_id = custom["event_id"].as_str().unwrap();
    assert_eq!(custom["sender"], hilde.user_id());
    let content = &custom["content"];
    let relation = &content["m.relates_to"];
    assert_eq!(relation["rel_type"], "m.annotation");
    assert_eq!(relation["event_id"], target);
    assert!(blobcat.url.starts_with("mxc://"));
    assert_eq!(relation["key"], blobcat.url);
    assert_eq!(content["com.beeper.reaction.shortcode"], ":blobcat:");

    // A normal emoji from the same person on the same message carries no pack name.
    hilde_timeline
        .toggle_reaction(&at_hilde, "👍")
        .await
        .unwrap();
    wait_for(&mut ivo_items, "both reactions at ivo", |items| {
        (reaction(items, said, &blobcat.url) == Some((1, false))
            && reaction(items, said, "👍") == Some((1, false)))
        .then_some(())
    })
    .await;
    let plain = in_history(&lab, &reader, &room, "the ordinary reaction", |event| {
        event["type"] == "m.reaction" && event["event_id"] != reaction_id
    })
    .await;
    assert_eq!(plain["content"]["m.relates_to"]["key"], "👍");
    assert!(
        plain["content"]
            .get("com.beeper.reaction.shortcode")
            .is_none()
    );

    // Tapping the picture again needs only its MXC key. The other reaction stays.
    hilde_timeline
        .toggle_reaction(&at_hilde, &blobcat.url)
        .await
        .unwrap();
    wait_for(&mut ivo_items, "only the thumb remains at ivo", |items| {
        (reaction(items, said, &blobcat.url).is_none()
            && reaction(items, said, "👍") == Some((1, false)))
        .then_some(())
    })
    .await;
    let removed = in_history(&lab, &reader, &room, "the reaction redacted", |event| {
        event["type"] == "m.room.redaction"
    })
    .await;
    assert_eq!(removed["sender"], hilde.user_id());
    // Room version 11 moved the target into the content.
    assert_eq!(
        removed["content"]["redacts"]
            .as_str()
            .or_else(|| removed["redacts"].as_str()),
        Some(reaction_id)
    );
}

/// The message with this text among these items, once the server has it: its event ID and
/// what it says of its thread.
fn message_and_thread(
    items: &[TimelineItem],
    wanted: &str,
) -> Option<(String, Option<smaltino_core::ThreadSummary>)> {
    items.iter().find_map(|item| match item {
        TimelineItem::Event {
            event_id: Some(event_id),
            body: EventBody::Text { text, .. },
            thread,
            ..
        } if text == wanted => Some((event_id.clone(), thread.clone())),
        _ => None,
    })
}

/// A thread hangs under a message: what is said in it is read there and not in the
/// conversation, where the message says how many answers it has and what the latest is.
#[allow(clippy::too_many_lines)]
#[tokio::test(flavor = "multi_thread")]
async fn a_thread_keeps_its_answers_apart() {
    let Some(lab) = lab_url() else { return };
    let dir = tempfile::tempdir().unwrap();
    let store = StoreConfig {
        base: dir.path().to_str().unwrap().to_owned(),
        key: None,
    };
    let run = common::run();
    let (coen_name, dirk_name) = (format!("coen{run}"), format!("dirk{run}"));
    register(&lab, &coen_name, "coen-secret-1").await;
    let dirk_id = register(&lab, &dirk_name, "dirk-secret-1").await;
    let (coen, _coen_sub, _coen_rooms) = syncing(&store, &lab, &coen_name, "coen-secret-1").await;
    let (dirk, _dirk_sub, mut dirk_rooms) =
        syncing(&store, &lab, &dirk_name, "dirk-secret-1").await;
    let room = coen
        .create_room(Some("Firing plan"), &[dirk_id.to_string()], true, None)
        .await
        .unwrap();
    wait_for(&mut dirk_rooms, "dirk's invitation", |rooms| {
        find(rooms, &room).map(|_| ())
    })
    .await;
    dirk.join_room(&room).await.unwrap();
    wait_until_known(&coen, &dirk).await;

    let (on_coen, mut coen_items) = channel::<Vec<TimelineItem>>();
    let coen_timeline = coen.open_timeline(&room, on_coen).await.unwrap();
    let (on_dirk, mut dirk_items) = channel::<Vec<TimelineItem>>();
    let _dirk_timeline = dirk.open_timeline(&room, on_dirk).await.unwrap();
    coen_timeline
        .send_text("who fires on Friday?")
        .await
        .unwrap();
    let (question, thread) = wait_for(&mut dirk_items, "the question at dirk", |items| {
        message_and_thread(items, "who fires on Friday?")
    })
    .await;
    assert_eq!(thread, None);

    // Dirk answers in a thread: an empty one until then, with the question on top.
    let (on_dirk_thread, mut dirk_thread_items) = channel::<Vec<TimelineItem>>();
    let dirk_thread = dirk
        .open_thread(&room, &question, on_dirk_thread)
        .await
        .unwrap();
    wait_for(
        &mut dirk_thread_items,
        "the question on top of dirk's thread",
        |items| has_text(items, "who fires on Friday?"),
    )
    .await;
    dirk_thread.send_text("I can, from nine").await.unwrap();
    wait_for(
        &mut dirk_thread_items,
        "the answer in dirk's thread",
        |items| has_text(items, "I can, from nine"),
    )
    .await;

    // In the conversation the question says so, at both; the answer itself is not there.
    for (who, items) in [("coen", &mut coen_items), ("dirk", &mut dirk_items)] {
        let now = wait_for(
            items,
            &format!("the thread under the question at {who}"),
            |items| {
                let (_, thread) = message_and_thread(items, "who fires on Friday?")?;
                let thread = thread?;
                (thread.replies == 1 && thread.latest_text.as_deref() == Some("I can, from nine"))
                    .then(|| items.clone())
            },
        )
        .await;
        assert_eq!(has_text(&now, "I can, from nine"), None, "at {who}");
    }

    // Coen opens the thread, reads it from the top, and answers there too.
    let (on_coen_thread, mut coen_thread_items) = channel::<Vec<TimelineItem>>();
    let coen_thread = coen
        .open_thread(&room, &question, on_coen_thread)
        .await
        .unwrap();
    wait_for(&mut coen_thread_items, "the thread at coen", |items| {
        has_text(items, "who fires on Friday?")?;
        has_text(items, "I can, from nine")
    })
    .await;
    coen_thread.send_text("then I glaze").await.unwrap();
    wait_for(
        &mut dirk_thread_items,
        "coen's answer in dirk's thread",
        |items| has_text(items, "then I glaze"),
    )
    .await;
    wait_for(&mut dirk_items, "two answers under the question", |items| {
        let (_, thread) = message_and_thread(items, "who fires on Friday?")?;
        let thread = thread?;
        (thread.replies == 2 && thread.latest_text.as_deref() == Some("then I glaze")).then_some(())
    })
    .await;

    // What is said in the conversation stays out of the thread.
    coen_timeline
        .send_text("and the kiln is booked")
        .await
        .unwrap();
    wait_for(&mut dirk_items, "the next message at dirk", |items| {
        has_text(items, "and the kiln is booked")
    })
    .await;
    let in_thread = dirk_thread_items.borrow().clone();
    assert_eq!(has_text(&in_thread, "and the kiln is booked"), None);

    // The room's threads in a list: this one, with its two answers. (The room is
    // encrypted: the latest answer comes from the server encrypted, and is not read here.)
    let threads = coen.room_threads(&room).await.unwrap();
    assert_eq!(threads.len(), 1, "{threads:?}");
    assert_eq!(threads[0].root_event_id, question);
    assert_eq!(threads[0].text, "who fires on Friday?");
    assert_eq!(threads[0].replies, 2);
    assert_eq!(threads[0].sender.user_id, coen.user_id());
}

/// A thread answered before one came, far back, is read first, as a find said in it is (the
/// thread opens over the conversation, which then goes to the message it hangs under): that
/// message still says how many answers it has, and the latest, in the part of the room opened
/// at it afterwards, and in the conversation paged back to it. With matrix-sdk 0.20.0,
/// opening the thread had the event cache keep a record of it that counted no answers (they
/// came from the server's list of them, not by sync), which the timeline took over the
/// server's own count: "0 replies" (vendor/README.md; iOS `ThreadTests`, 2026-12-01). And a
/// thread opened under a message and left without an answer puts no thread under it.
#[allow(clippy::too_many_lines)]
#[tokio::test(flavor = "multi_thread")]
async fn a_thread_read_first_still_counts_its_answers_under_its_message() {
    const AFTER: usize = 50;
    let Some(lab) = lab_url() else { return };
    let dir = tempfile::tempdir().unwrap();
    let store = StoreConfig {
        base: dir.path().to_str().unwrap().to_owned(),
        key: None,
    };
    let run = common::run();
    let (yke_name, xan_name) = (format!("ykef{run}"), format!("xanf{run}"));
    register(&lab, &yke_name, "yke-secret-1").await;
    let xan_id = register(&lab, &xan_name, "xan-secret-1").await;
    let (yke, _yke_sub, _yke_rooms) = syncing(&store, &lab, &yke_name, "yke-secret-1").await;
    let room = yke
        .create_room(Some("Glaze notes"), &[xan_id.to_string()], false, None)
        .await
        .unwrap();
    let (on_yke, mut yke_items) = channel::<Vec<TimelineItem>>();
    let yke_timeline = yke.open_timeline(&room, on_yke).await.unwrap();
    yke_timeline
        .send_text("which glaze for the tall vases?")
        .await
        .unwrap();
    let (question, _) = wait_for(&mut yke_items, "the question, sent", |items| {
        message_and_thread(items, "which glaze for the tall vases?")
    })
    .await;
    let (on_yke_thread, mut yke_thread_items) = channel::<Vec<TimelineItem>>();
    let yke_thread = yke
        .open_thread(&room, &question, on_yke_thread)
        .await
        .unwrap();
    for answer in ["the celadon, thinly", "or the tenmoku over iron"] {
        yke_thread.send_text(answer).await.unwrap();
        wait_for(&mut yke_thread_items, answer, |items| {
            is_sent(items, answer)
        })
        .await;
    }
    drop(yke_thread);
    // More after it than a sync brings of a room that is joined: the answers come to Xan
    // only from the server's list of the thread's answers, as with a find far back.
    for n in 1..=AFTER {
        yke_timeline
            .send_text(&format!("vase {n} is trimmed"))
            .await
            .unwrap();
    }
    wait_while_sending(&mut yke_items, "all of it sent", |items| {
        is_sent(items, &format!("vase {AFTER} is trimmed"))
    })
    .await;

    let (xan, _xan_sub, mut xan_rooms) = syncing(&store, &lab, &xan_name, "xan-secret-1").await;
    wait_for(&mut xan_rooms, "xan's invitation", |rooms| {
        find(rooms, &room).map(|_| ())
    })
    .await;
    xan.join_room(&room).await.unwrap();
    let counted = |items: &Vec<TimelineItem>| {
        let (_, thread) = message_and_thread(items, "which glaze for the tall vases?")?;
        let thread = thread?;
        (thread.replies == 2 && thread.latest_text.as_deref() == Some("or the tenmoku over iron"))
            .then_some(())
    };

    // The thread first, with both answers in it.
    let (on_xan_thread, mut xan_thread_items) = channel::<Vec<TimelineItem>>();
    let xan_thread = xan
        .open_thread(&room, &question, on_xan_thread)
        .await
        .unwrap();
    wait_for(&mut xan_thread_items, "the thread at xan", |items| {
        has_text(items, "which glaze for the tall vases?")?;
        has_text(items, "the celadon, thinly")?;
        has_text(items, "or the tenmoku over iron")
    })
    .await;

    // Then the room, opened at the question: two answers under it, and the latest.
    let (on_xan_at, mut xan_at_items) = channel::<Vec<TimelineItem>>();
    let _xan_at = xan
        .open_timeline_at(&room, &question, on_xan_at)
        .await
        .unwrap();
    wait_for(
        &mut xan_at_items,
        "two answers under the question, where the room is opened at it",
        counted,
    )
    .await;
    drop(xan_thread);

    // And the conversation, paged back to the question.
    let (on_xan, mut xan_items) = channel::<Vec<TimelineItem>>();
    let xan_timeline = xan.open_timeline(&room, on_xan).await.unwrap();
    let mut steps = 0;
    while message_and_thread(&xan_items.borrow(), "which glaze for the tall vases?").is_none() {
        if xan_timeline.paginate_backwards(20).await.unwrap() {
            break;
        }
        steps += 1;
        assert!(steps < 20, "the question was never reached");
    }
    wait_for(
        &mut xan_items,
        "two answers under the question, in the conversation",
        counted,
    )
    .await;

    // A thread opened under a message and left without an answer is no thread there.
    let latest = format!("vase {AFTER} is trimmed");
    let (vase, _) = wait_for(&mut xan_items, "the latest message", |items| {
        message_and_thread(items, &latest)
    })
    .await;
    let (on_empty, mut empty_items) = channel::<Vec<TimelineItem>>();
    let empty = xan.open_thread(&room, &vase, on_empty).await.unwrap();
    wait_for(&mut empty_items, "the empty thread", |items| {
        has_text(items, &latest)
    })
    .await;
    drop(empty);
    drop(xan_timeline);
    let (on_again, mut again_items) = channel::<Vec<TimelineItem>>();
    let _again = xan.open_timeline(&room, on_again).await.unwrap();
    let (_, thread) = wait_for(&mut again_items, "the latest message, again", |items| {
        message_and_thread(items, &latest)
    })
    .await;
    assert_eq!(thread, None, "no thread under the latest message");
}

/// What stands in a conversation, in order: the text of each message, and `"(new)"` for
/// the line above what is new.
fn texts_and_new_line(items: &[TimelineItem]) -> Vec<String> {
    items
        .iter()
        .filter_map(|item| match item {
            TimelineItem::ReadMarker { .. } => Some("(new)".to_owned()),
            other => text_of(other).map(str::to_owned),
        })
        .collect()
}

/// The line above what is new stands where the reader was when they left the
/// conversation, however much was said since and however fast it is read on coming back.
#[tokio::test(flavor = "multi_thread")]
async fn the_new_line_stands_where_the_reader_left() {
    let Some(lab) = lab_url() else { return };
    let dir = tempfile::tempdir().unwrap();
    let store = StoreConfig {
        base: dir.path().to_str().unwrap().to_owned(),
        key: None,
    };
    let run = common::run();
    let (emma_name, finn_name) = (format!("emma{run}"), format!("finn{run}"));
    register(&lab, &emma_name, "emma-secret-1").await;
    let finn_id = register(&lab, &finn_name, "finn-secret-1").await;
    let (emma, _emma_sub, _emma_rooms) = syncing(&store, &lab, &emma_name, "emma-secret-1").await;
    let (finn, _finn_sub, mut finn_rooms) =
        syncing(&store, &lab, &finn_name, "finn-secret-1").await;
    let room = emma
        .create_room(Some("Glaze notes"), &[finn_id.to_string()], false, None)
        .await
        .unwrap();
    wait_for(&mut finn_rooms, "finn's invitation", |rooms| {
        find(rooms, &room).map(|_| ())
    })
    .await;
    finn.join_room(&room).await.unwrap();
    let (on_emma, _emma_items) = channel::<Vec<TimelineItem>>();
    let emma_timeline = emma.open_timeline(&room, on_emma).await.unwrap();

    // Finn reads the first message, and leaves.
    let (on_finn, mut finn_items) = channel::<Vec<TimelineItem>>();
    let finn_timeline = finn.open_timeline(&room, on_finn).await.unwrap();
    emma_timeline.send_text("one").await.unwrap();
    let (one, _) = wait_for(&mut finn_items, "the first message at finn", |items| {
        message_and_thread(items, "one")
    })
    .await;
    finn_timeline.mark_as_read().await.unwrap();
    finn_timeline.mark_left_at(&one).await.unwrap();
    drop(finn_timeline);

    // More is said. Back, Finn reads it all at once, as an interface does on opening.
    for text in ["two", "three", "four"] {
        emma_timeline.send_text(text).await.unwrap();
    }
    wait_for(&mut finn_rooms, "the news in finn's list", |rooms| {
        (find(rooms, &room)?.latest.as_ref()?.text == "four").then_some(())
    })
    .await;
    let (on_finn, mut finn_items) = channel::<Vec<TimelineItem>>();
    let finn_timeline = finn.open_timeline(&room, on_finn).await.unwrap();
    finn_timeline.mark_as_read().await.unwrap();
    wait_for(
        &mut finn_items,
        "the line after the first message",
        |items| {
            (texts_and_new_line(items) == ["one", "(new)", "two", "three", "four"]).then_some(())
        },
    )
    .await;
    // It stays there while he looks, also when something more comes in.
    emma_timeline.send_text("five").await.unwrap();
    wait_for(
        &mut finn_items,
        "the line still after the first message",
        |items| {
            (texts_and_new_line(items) == ["one", "(new)", "two", "three", "four", "five"])
                .then_some(())
        },
    )
    .await;
}

/// Leaving a conversation without closing it, as an app that is put away with it open
/// does, moves its line too: back, what is new begins where the reader left it then, and
/// the way to what is new leads there; not to where they had left it the time before it
/// was opened. (It led there on iOS after a night away, far above what came in the night,
/// 25 November 2026.)
#[tokio::test(flavor = "multi_thread")]
async fn the_new_line_follows_a_reader_who_left_it_open() {
    let Some(lab) = lab_url() else { return };
    let dir = tempfile::tempdir().unwrap();
    let store = StoreConfig {
        base: dir.path().to_str().unwrap().to_owned(),
        key: None,
    };
    let run = common::run();
    let (nell_name, otto_name) = (format!("nell{run}"), format!("otto{run}"));
    register(&lab, &nell_name, "nell-secret-1").await;
    let otto_id = register(&lab, &otto_name, "otto-secret-1").await;
    let (nell, _nell_sub, _nell_rooms) = syncing(&store, &lab, &nell_name, "nell-secret-1").await;
    let (otto, _otto_sub, mut otto_rooms) =
        syncing(&store, &lab, &otto_name, "otto-secret-1").await;
    let room = nell
        .create_room(Some("Kiln log"), &[otto_id.to_string()], false, None)
        .await
        .unwrap();
    wait_for(&mut otto_rooms, "otto's invitation", |rooms| {
        find(rooms, &room).map(|_| ())
    })
    .await;
    otto.join_room(&room).await.unwrap();
    let (on_nell, _nell_items) = channel::<Vec<TimelineItem>>();
    let nell_timeline = nell.open_timeline(&room, on_nell).await.unwrap();

    // Otto reads the first message and closes the conversation; more is said, and he
    // opens it again: the line stands after the first message.
    let (on_otto, mut otto_items) = channel::<Vec<TimelineItem>>();
    let otto_timeline = otto.open_timeline(&room, on_otto).await.unwrap();
    nell_timeline.send_text("one").await.unwrap();
    let (one, _) = wait_for(&mut otto_items, "the first message at otto", |items| {
        message_and_thread(items, "one")
    })
    .await;
    otto_timeline.mark_as_read().await.unwrap();
    otto_timeline.mark_left_at(&one).await.unwrap();
    drop(otto_timeline);
    nell_timeline.send_text("two").await.unwrap();
    wait_for(&mut otto_rooms, "the news in otto's list", |rooms| {
        (find(rooms, &room)?.latest.as_ref()?.text == "two").then_some(())
    })
    .await;
    let (on_otto, mut otto_items) = channel::<Vec<TimelineItem>>();
    let otto_timeline = otto.open_timeline(&room, on_otto).await.unwrap();
    wait_for(
        &mut otto_items,
        "the line after the first message",
        |items| (texts_and_new_line(items) == ["one", "(new)", "two"]).then_some(()),
    )
    .await;
    assert_eq!(otto_timeline.left_at().as_deref(), Some(one.as_str()));

    // He reads on while it is open, and puts the app away with it open: that is leaving.
    nell_timeline.send_text("three").await.unwrap();
    let (three, _) = wait_for(&mut otto_items, "the third message at otto", |items| {
        message_and_thread(items, "three")
    })
    .await;
    otto_timeline.mark_as_read().await.unwrap();
    otto_timeline.mark_left_at(&three).await.unwrap();
    assert_eq!(
        otto_timeline.left_at().as_deref(),
        Some(three.as_str()),
        "the way to what is new leads to where he left it now"
    );
    // (No line with nothing under it.)
    wait_for(&mut otto_items, "no line at the foot", |items| {
        (texts_and_new_line(items) == ["one", "two", "three"]).then_some(())
    })
    .await;

    // What is said while he is away comes in under the line where he left.
    for text in ["four", "five"] {
        nell_timeline.send_text(text).await.unwrap();
    }
    wait_for(&mut otto_items, "the line after where he left", |items| {
        (texts_and_new_line(items) == ["one", "two", "three", "(new)", "four", "five"])
            .then_some(())
    })
    .await;
}

/// What a conversation shows, in order, for the line above what is new: the words of each
/// message (a picture's caption, else its file's name; a poll's question), and `"(new)"`
/// for the line.
fn said_and_new_line(items: &[TimelineItem]) -> Vec<String> {
    items
        .iter()
        .filter_map(|item| match item {
            TimelineItem::ReadMarker { .. } => Some("(new)".to_owned()),
            TimelineItem::Event { body, .. } => Some(match body {
                EventBody::Media { text, filename, .. } if text.is_empty() => filename.clone(),
                EventBody::Text { text, .. } | EventBody::Media { text, .. } => text.clone(),
                EventBody::Poll { question, .. } => question.clone(),
                _ => return None,
            }),
            _ => None,
        })
        .collect()
}

/// The event ID of what says `words` (as `said_and_new_line` has it), once it has one.
fn sent_as(items: &[TimelineItem], words: &str) -> Option<String> {
    items.iter().find_map(|item| match item {
        TimelineItem::Event {
            event_id: Some(id), ..
        } if said_and_new_line(std::slice::from_ref(item)) == [words] => Some(id.clone()),
        _ => None,
    })
}

/// Up to where `app`'s account has read `room`, as the server keeps it (`m.fully_read`).
async fn fully_read_at(lab: &str, app: &App, room: &str) -> Option<String> {
    let me = app.user_id().replace('@', "%40").replace(':', "%3A");
    let room = room.replace('!', "%21").replace(':', "%3A");
    let answer: serde_json::Value = reqwest::Client::new()
        .get(format!(
            "{lab}/_matrix/client/v3/user/{me}/rooms/{room}/account_data/m.fully_read"
        ))
        .bearer_auth(token(app))
        .send()
        .await
        .ok()?
        .json()
        .await
        .ok()?;
    answer["event_id"].as_str().map(str::to_owned)
}

/// Waits until the server has `app`'s account read `room` up to `event`.
async fn wait_for_fully_read(lab: &str, app: &App, room: &str, event: &str) {
    let started = std::time::Instant::now();
    loop {
        let now = fully_read_at(lab, app, room).await;
        if now.as_deref() == Some(event) {
            eprintln!(
                "{:>6} ms  read up to {event} at the server",
                started.elapsed().as_millis()
            );
            return;
        }
        assert!(
            started.elapsed() < TIMEOUT,
            "the server never had the room read up to {event}: {now:?}"
        );
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
}

/// What one writes oneself is never new to one. Sent with the conversation open, two
/// pictures, the first with a caption, and a message right after them; a poll; a message
/// forwarded from another room: no line above what is new comes over any of them, the
/// way to what is new leads nowhere, and nothing is unread in the list; the place the
/// reader has read up to moves down past them, at the server too, so that another device
/// of theirs draws no line over them either. Only what others say after them comes under
/// the line.
///
/// Opened again, the conversation also has her messages in the order sent. As soon as the
/// pictures and the message are sent she opens the frame shop, and three more rooms beside
/// it at once, the conversation still open: the studio wall is one of the list from then
/// on, as a room left for one other was before such a room stayed delivered in full for a
/// while (`full_rooms.rs`: ten minutes, and the three read last). What the sync had not
/// brought of it yet then comes "limited" where it is more than one, and stays where the
/// SDK put it (`pictures_files_and_words_reach_the_room_in_the_order_sent`). With our change
/// to matrix-sdk switched off, the second picture stood above the first in 16 of 40 runs
/// on asaroton; with the shop alone, opened after the poll, the order opened again was
/// right in every run (2 of 20 failed before that, where the place read up to stopped
/// short). That the studio wall is one of the list is checked at the proxy, in what her
/// room list asks for.
#[allow(clippy::too_many_lines)] // one story, told in order
#[tokio::test(flavor = "multi_thread")]
async fn ones_own_messages_are_never_new() {
    let Some(lab) = lab_url() else { return };
    // Pia through the proxy, which sees what her room list asks for.
    let proxy = Proxy::start(&lab);
    let dir = tempfile::tempdir().unwrap();
    let store = StoreConfig {
        base: dir.path().to_str().unwrap().to_owned(),
        key: None,
    };
    let run = common::run();
    let (pia_name, rob_name) = (format!("pia{run}"), format!("rob{run}"));
    register(&lab, &pia_name, "pia-secret-1").await;
    let rob_id = register(&lab, &rob_name, "rob-secret-1").await;
    let (pia, _pia_sub, mut pia_rooms) =
        syncing(&store, proxy.url(), &pia_name, "pia-secret-1").await;
    let (rob, _rob_sub, mut rob_rooms) = syncing(&store, &lab, &rob_name, "rob-secret-1").await;
    let room = pia
        .create_room(Some("Studio wall"), &[rob_id.to_string()], false, None)
        .await
        .unwrap();
    let elsewhere = pia
        .create_room(Some("Frame shop"), &[rob_id.to_string()], false, None)
        .await
        .unwrap();
    let mut beside = Vec::new();
    for name in ["Gallery", "Hanging plan", "Invoices"] {
        beside.push(pia.create_room(Some(name), &[], false, None).await.unwrap());
    }
    wait_for(&mut pia_rooms, "pia's rooms", |rooms| {
        beside
            .iter()
            .all(|other| find(rooms, other).is_some())
            .then_some(())
    })
    .await;
    wait_for(&mut rob_rooms, "rob's invitations", |rooms| {
        (find(rooms, &room).is_some() && find(rooms, &elsewhere).is_some()).then_some(())
    })
    .await;
    rob.join_room(&room).await.unwrap();
    rob.join_room(&elsewhere).await.unwrap();
    let (on_rob, _rob_items) = channel::<Vec<TimelineItem>>();
    let rob_timeline = rob.open_timeline(&room, on_rob).await.unwrap();

    // Pia reads what Rob says, and leaves the conversation there.
    let (on_pia, mut pia_items) = channel::<Vec<TimelineItem>>();
    let pia_timeline = pia.open_timeline(&room, on_pia).await.unwrap();
    rob_timeline.send_text("the frames came").await.unwrap();
    let frames = wait_for(&mut pia_items, "rob's message at pia", |items| {
        sent_as(items, "the frames came")
    })
    .await;
    pia_timeline.mark_as_read().await.unwrap();
    pia_timeline.mark_left_at(&frames).await.unwrap();
    drop(pia_timeline);
    wait_for_fully_read(&lab, &pia, &room, &frames).await;
    // (Read as far as the device counts too: else something was unread as the
    // conversation was opened again, and the way to what is new rightly led to it.)
    wait_for(&mut pia_rooms, "rob's message read, in the list", |rooms| {
        let summary = find(rooms, &room)?;
        (summary.latest.as_ref()?.text == "the frames came" && summary.unread_messages == 0)
            .then_some(())
    })
    .await;

    // Back in it, she sends two pictures, the first with a caption, and a message right
    // after them, without waiting for any of them.
    let (on_pia, mut pia_seen) = collecting::<Vec<TimelineItem>>();
    let pia_timeline = pia.open_timeline(&room, on_pia).await.unwrap();
    let latest = |seen: &Vec<Vec<TimelineItem>>| seen.last().cloned().unwrap_or_default();
    wait_for(&mut pia_seen, "the conversation at pia", |seen| {
        has_text(&latest(seen), "the frames came")
    })
    .await;
    let picture = |filename: &str, caption: Option<&str>| Attachment {
        filename: filename.to_owned(),
        mime: "image/png".to_owned(),
        bytes: PICTURE.to_vec(),
        width: Some(64),
        height: Some(48),
        duration: None,
        caption: caption.map(str::to_owned),
        thumbnail: None,
        voice: None,
    };
    pia_timeline
        .send_file(picture("before.png", Some("the wall, before")))
        .await
        .unwrap();
    pia_timeline
        .send_file(picture("after.png", None))
        .await
        .unwrap();
    pia_timeline.send_text("and after").await.unwrap();
    let last = wait_for(&mut pia_seen, "all three sent", |seen| {
        let items = latest(seen);
        sent_as(&items, "the wall, before")?;
        sent_as(&items, "after.png")?;
        sent_as(&items, "and after")
    })
    .await;
    // Then she opens the frame shop, and three more rooms beside it, the conversation still
    // open; from now on the studio wall is one of the list.
    let asked_before = room_list_asked(&proxy, &pia).await;
    let (on_shop, mut shop_items) = channel::<Vec<TimelineItem>>();
    let (shop, opened) = tokio::join!(
        pia.open_timeline(&elsewhere, on_shop),
        futures_util::future::join_all(beside.iter().map(|other| {
            let (on_other, _other_items) = channel::<Vec<TimelineItem>>();
            pia.open_timeline(other, on_other)
        })),
    );
    let shop = shop.unwrap();
    let _beside: Vec<_> = opened.into_iter().map(Result::unwrap).collect();
    one_of_the_list_again(&proxy, &pia, &room, asked_before).await;
    wait_for_fully_read(&lab, &pia, &room, &last).await;

    // A poll, and a message forwarded from the shop.
    pia_timeline
        .send_poll(
            "Which frame?",
            &["oak".to_owned(), "ash".to_owned()],
            false,
            false,
        )
        .await
        .unwrap();
    let poll = wait_for(&mut pia_seen, "the poll sent", |seen| {
        sent_as(&latest(seen), "Which frame?")
    })
    .await;
    wait_for_fully_read(&lab, &pia, &room, &poll).await;
    let (on_rob_shop, _rob_shop_items) = channel::<Vec<TimelineItem>>();
    let rob_shop = rob.open_timeline(&elsewhere, on_rob_shop).await.unwrap();
    rob_shop.send_text("oak is on offer").await.unwrap();
    let offer = wait_for(&mut shop_items, "the offer at pia", |items| {
        items.iter().find_map(|item| match item {
            TimelineItem::Event { id, .. } if text_of(item) == Some("oak is on offer") => {
                Some(id.clone())
            }
            _ => None,
        })
    })
    .await;
    shop.forward(&offer, &room).await.unwrap();
    let forwarded = wait_for(&mut pia_seen, "the forwarded message", |seen| {
        sent_as(&latest(seen), "oak is on offer")
    })
    .await;
    wait_for_fully_read(&lab, &pia, &room, &forwarded).await;

    // None of it ever came under a line, and the way to what is new leads nowhere.
    let all = pia_seen.borrow().clone();
    if let Some(lined) = all
        .iter()
        .map(|items| said_and_new_line(items))
        .find(|said| said.iter().any(|s| s == "(new)"))
    {
        panic!("a line over her own messages: {lined:?}");
    }
    assert_eq!(pia_timeline.left_at(), None, "the way to what is new");

    // Nothing unread, as the list says and as the device counts it, which has her read up
    // to the last of it.
    wait_for(&mut pia_rooms, "nothing unread in the list", |rooms| {
        let summary = find(rooms, &room)?;
        (summary.latest.as_ref()?.text.contains("oak is on offer")
            && summary.unread_messages == 0
            && summary.unread_notifications == 0
            && summary.unread_mentions == 0
            && !summary.marked_unread)
            .then_some(())
    })
    .await;
    let sdk_room = pia
        .client()
        .get_room(<&matrix_sdk::ruma::RoomId>::try_from(room.as_str()).unwrap())
        .unwrap();
    let started = std::time::Instant::now();
    loop {
        let receipts = sdk_room.read_receipts();
        let at = receipts
            .latest_active
            .as_ref()
            .map(|r| r.event_id.to_string());
        if at.as_deref() == Some(forwarded.as_str()) && receipts.num_unread == 0 {
            break;
        }
        assert!(
            started.elapsed() < TIMEOUT,
            "read up to {at:?}, {} unread",
            receipts.num_unread
        );
        tokio::time::sleep(Duration::from_millis(200)).await;
    }

    // Opened again, and on another device of hers: no line over any of it.
    drop(pia_timeline);
    let (on_pia, mut pia_items) = channel::<Vec<TimelineItem>>();
    let pia_timeline = pia.open_timeline(&room, on_pia).await.unwrap();
    let other_dir = tempfile::tempdir().unwrap();
    let other_store = StoreConfig {
        base: other_dir.path().to_str().unwrap().to_owned(),
        key: None,
    };
    let (pia_too, _pia_too_sub, mut pia_too_rooms) =
        syncing(&other_store, &lab, &pia_name, "pia-secret-1").await;
    wait_for(
        &mut pia_too_rooms,
        "the room on her other device",
        |rooms| find(rooms, &room).map(|_| ()),
    )
    .await;
    let (on_pia_too, mut pia_too_items) = channel::<Vec<TimelineItem>>();
    let pia_too_timeline = pia_too.open_timeline(&room, on_pia_too).await.unwrap();
    let everything = [
        "the frames came",
        "the wall, before",
        "after.png",
        "and after",
        "Which frame?",
        "oak is on offer",
    ];
    // (What came before is loaded where it is not held, as an app does: her other device
    // has of the room what the sync brought since it signed in, and here what had not come
    // yet when the other rooms were opened came as to a room of the list, "limited" where it
    // was more than one, and the device kept only the latest of it.)
    for (timeline, items) in [
        (&pia_timeline, &mut pia_items),
        (&pia_too_timeline, &mut pia_too_items),
    ] {
        let started = std::time::Instant::now();
        while has_text(&items.borrow(), "the frames came").is_none() {
            assert!(started.elapsed() < TIMEOUT, "rob's message never loaded");
            timeline.paginate_backwards(20).await.unwrap();
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
    }
    for (items, whose) in [
        (&mut pia_items, "here"),
        (&mut pia_too_items, "on her other device"),
    ] {
        wait_for(
            items,
            &format!("all of it, without a line, {whose}"),
            |items| {
                let said = said_and_new_line(items);
                let at = said.iter().position(|s| s == "the frames came")?;
                (said[at..] == everything).then_some(())
            },
        )
        .await;
    }
    assert_eq!(
        pia_timeline.left_at(),
        None,
        "the way to what is new, opened again"
    );
    assert_eq!(
        pia_too_timeline.left_at(),
        None,
        "the way to what is new, elsewhere"
    );

    // What Rob says now is new: it comes under the line, under all of hers.
    rob_timeline.send_text("oak it is").await.unwrap();
    for (items, whose) in [
        (&mut pia_items, "here"),
        (&mut pia_too_items, "on her other device"),
    ] {
        wait_for(
            items,
            &format!("rob's answer under the line, {whose}"),
            |items| {
                let said = said_and_new_line(items);
                let at = said.iter().position(|s| s == "the frames came")?;
                let (hers, new) = said[at..].split_at((said.len() - at).checked_sub(2)?);
                (hers == everything && new == ["(new)", "oak it is"]).then_some(())
            },
        )
        .await;
    }
}

/// What a conversation shows of each message of one's own, in order: its words (a file's
/// caption, else its name; a poll's question; a place's description).
fn shown_in_order(items: &[TimelineItem]) -> Vec<String> {
    items
        .iter()
        .filter_map(|item| match item {
            TimelineItem::Event { body, .. } => match body {
                EventBody::Media { text, filename, .. } if text.is_empty() => {
                    Some(filename.clone())
                }
                EventBody::Text { text, .. } | EventBody::Media { text, .. } => Some(text.clone()),
                EventBody::Poll { question, .. } => Some(question.clone()),
                EventBody::Location { description, .. } => description.clone(),
                _ => None,
            },
            _ => None,
        })
        .collect()
}

/// The event IDs of `room`'s messages in the order in which the server holds them, as
/// `/messages` gives them, once all of `ids` are among them. (Synapse may leave one just
/// sent out of it for a moment.)
async fn held_in_order(lab: &str, app: &App, room: &str, ids: &[String]) -> Vec<String> {
    let http = reqwest::Client::new();
    let started = std::time::Instant::now();
    loop {
        let history: serde_json::Value = http
            .get(format!(
                "{lab}/_matrix/client/v3/rooms/{room}/messages?dir=f&limit=200"
            ))
            .bearer_auth(token(app))
            .send()
            .await
            .expect("lab server reachable")
            .json()
            .await
            .expect("a JSON response");
        let held: Vec<String> = history["chunk"]
            .as_array()
            .expect("events")
            .iter()
            .filter_map(|event| event["event_id"].as_str().map(str::to_owned))
            .filter(|id| ids.contains(id))
            .collect();
        if held.len() == ids.len() {
            return held;
        }
        assert!(
            started.elapsed() < TIMEOUT,
            "the server never held all of {ids:?}, only {held:?}"
        );
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
}

/// The room list's sync requests that `app` has sent through `proxy`, as a query of its log.
fn room_list_of(app: &App) -> serde_json::Value {
    serde_json::json!({
        "path": ANY_SYNC, "body": r#""conn_id":"room-list""#, "token": common::token(app),
        "bodies": true,
    })
}

/// The number of the last request of `app`'s room list that `proxy` has seen (0 for none).
async fn room_list_asked(proxy: &Proxy, app: &App) -> u64 {
    proxy
        .log(&room_list_of(app))
        .await
        .last()
        .map_or(0, |p| p.id)
}

/// Waits until `app`'s room list, in a request after the one numbered `after`, no longer asks
/// the sync for `room` in full (`full_rooms.rs`): the room is one of the list again, of which
/// the sync brings the newest event alone, and says "limited" when more came.
async fn one_of_the_list_again(proxy: &Proxy, app: &App, room: &str, after: u64) {
    let what = format!("{room} no longer asked for in full");
    proxy
        .wait_for(&what, &room_list_of(app), |passed| {
            passed
                .iter()
                .filter(|p| p.id > after)
                .filter_map(|p| serde_json::from_str::<serde_json::Value>(p.body.as_deref()?).ok())
                .any(|asked| asked["room_subscriptions"].get(room).is_none())
                .then_some(())
        })
        .await;
}

/// What is sent in a room reaches it in the order in which it was sent, whatever it is, and
/// the conversation shows it in that order. A picture's file is uploaded before its message
/// can go, while words go at once; and the SDK puts each message it sent at the end of the
/// room at once, and once more where the sync brings it. When the sync brought the pictures
/// after the words written right after them had been put in, the words stood above the
/// pictures, and stayed there when the sync never brought them but in a limited answer, as
/// for a room no longer on screen: opened again, the conversation had a message sent after
/// two pictures above them, on asaroton often (2 December 2026). Our change to matrix-sdk
/// keeps what the send queue put in behind what the sync brings (vendor/README.md).
///
/// Sent as the apps send, each without waiting for the one before, and the conversation is
/// left for others as soon as they are sent, while someone else goes on in it: shown in the
/// order sent as they are queued, held in it by the server, and shown in it when the
/// conversation is opened again. A few rounds, as the sync does not always answer at that
/// moment. Left for four rooms at once: a room left for another is still delivered in full
/// for ten minutes, and so are the three read last (`full_rooms.rs`). Left for one, the
/// darkroom stayed delivered in full, and the test passed on asaroton with our change to
/// matrix-sdk switched off (5 of 5; left for four, 0 of 5). At once, so that it is let go of
/// as soon as Sjoerd goes, as it was for one room before. That it is a room of the list
/// again is checked at the proxy, in what his room list asks for.
#[allow(clippy::too_many_lines)] // one story, told in order
#[tokio::test(flavor = "multi_thread")]
async fn pictures_files_and_words_reach_the_room_in_the_order_sent() {
    let Some(lab) = lab_url() else { return };
    // Sjoerd through the proxy, which sees what his room list asks for.
    let proxy = Proxy::start(&lab);
    let dir = tempfile::tempdir().unwrap();
    let store = StoreConfig {
        base: dir.path().to_str().unwrap().to_owned(),
        key: None,
    };
    let run = common::run();
    let (sjoerd_name, wobbe_name) = (format!("sjoerd{run}"), format!("wobbe{run}"));
    register(&lab, &sjoerd_name, "sjoerd-secret-1").await;
    let wobbe_id = register(&lab, &wobbe_name, "wobbe-secret-1").await;
    let (sjoerd, _sjoerd_sub, mut sjoerd_rooms) =
        syncing(&store, proxy.url(), &sjoerd_name, "sjoerd-secret-1").await;
    let (wobbe, _wobbe_sub, mut wobbe_rooms) =
        syncing(&store, &lab, &wobbe_name, "wobbe-secret-1").await;
    let room = sjoerd
        .create_room(Some("Darkroom"), &[wobbe_id.to_string()], false, None)
        .await
        .unwrap();
    let mut elsewhere = Vec::new();
    for name in ["Supply shop", "Frame maker", "Paper mill", "Chemist"] {
        elsewhere.push(
            sjoerd
                .create_room(Some(name), &[], false, None)
                .await
                .unwrap(),
        );
    }
    wait_for(&mut wobbe_rooms, "wobbe's invitation", |rooms| {
        find(rooms, &room).map(|_| ())
    })
    .await;
    wobbe.join_room(&room).await.unwrap();
    let (on_wobbe, _wobbe_items) = channel::<Vec<TimelineItem>>();
    let wobbe_timeline = wobbe.open_timeline(&room, on_wobbe).await.unwrap();
    wait_for(&mut sjoerd_rooms, "all the rooms at sjoerd", |rooms| {
        (find(rooms, &room).is_some() && elsewhere.iter().all(|other| find(rooms, other).is_some()))
            .then_some(())
    })
    .await;
    let picture = |filename: String, caption: Option<String>| Attachment {
        filename,
        mime: "image/png".to_owned(),
        bytes: PICTURE.to_vec(),
        width: Some(64),
        height: Some(48),
        duration: None,
        caption,
        thumbnail: None,
        voice: None,
    };
    for round in 1..=3 {
        let (on_items, mut items) = channel::<Vec<TimelineItem>>();
        let timeline = std::sync::Arc::new(sjoerd.open_timeline(&room, on_items).await.unwrap());
        let written = [
            format!("negative-{round}.png"),
            format!("the print, round {round}"),
            format!("dry by noon, round {round}"),
            format!("notes-{round}.txt"),
            format!("framed by friday, round {round}"),
        ];
        // Each sent on its own, as the apps do. (Started in the order in which they were
        // made, as on an app's main thread: tokio's own threads would start them in any
        // order.)
        let sending = tokio::task::LocalSet::new();
        sending
            .run_until(async {
                let [first, caption, words, file, last] = written.clone();
                let calls = [
                    tokio::task::spawn_local({
                        let timeline = timeline.clone();
                        async move { timeline.send_file(picture(first, None)).await }
                    }),
                    tokio::task::spawn_local({
                        let timeline = timeline.clone();
                        let name = format!("print-{round}.png");
                        async move { timeline.send_file(picture(name, Some(caption))).await }
                    }),
                    tokio::task::spawn_local({
                        let timeline = timeline.clone();
                        async move { timeline.send_text(&words).await }
                    }),
                    tokio::task::spawn_local({
                        let timeline = timeline.clone();
                        async move {
                            timeline
                                .send_file(Attachment {
                                    filename: file,
                                    mime: "text/plain".to_owned(),
                                    bytes: b"stop bath 30 s, fixer 5 min".to_vec(),
                                    width: None,
                                    height: None,
                                    duration: None,
                                    caption: None,
                                    thumbnail: None,
                                    voice: None,
                                })
                                .await
                        }
                    }),
                    tokio::task::spawn_local({
                        let timeline = timeline.clone();
                        async move { timeline.send_text(&last).await }
                    }),
                ];
                for call in calls {
                    call.await.unwrap().unwrap();
                }
            })
            .await;
        // Shown at once in the order sent, as they are queued. (Each once: for a moment a
        // message can be there both as sent and as being sent.)
        let queued = wait_for(&mut items, "all of them shown", |items| {
            let ours = ours_in_order(items, &written);
            let mut each = ours.clone();
            each.sort();
            each.dedup();
            (ours.len() == written.len() && each.len() == written.len()).then_some(ours)
        })
        .await;
        assert_eq!(queued, written, "as they were queued, round {round}");

        // Once they are all sent, Sjoerd goes elsewhere at once, and Wobbe goes on in the
        // darkroom.
        wait_for(&mut items, "all of them sent", |items| {
            written
                .iter()
                .all(|said| sent_as_shown(items, said).is_some())
                .then_some(())
        })
        .await;
        let asked_before = room_list_asked(&proxy, &sjoerd).await;
        let opened = futures_util::future::join_all(elsewhere.iter().map(|other| {
            let (on_other, _other_items) = channel::<Vec<TimelineItem>>();
            sjoerd.open_timeline(other, on_other)
        }))
        .await;
        let shops: Vec<_> = opened.into_iter().map(Result::unwrap).collect();
        one_of_the_list_again(&proxy, &sjoerd, &room, asked_before).await;
        drop(timeline);
        let answer = format!("lovely, round {round}");
        wobbe_timeline.send_text(&answer).await.unwrap();
        wait_for(
            &mut sjoerd_rooms,
            "wobbe's answer in sjoerd's list",
            |rooms| (find(rooms, &room)?.latest.as_ref()?.text == answer).then_some(()),
        )
        .await;
        drop(shops);

        // Back in the darkroom: in the order sent, as far as it is paged back, and at the
        // server.
        let (on_items, mut items) = channel::<Vec<TimelineItem>>();
        let timeline = sjoerd.open_timeline(&room, on_items).await.unwrap();
        let started = std::time::Instant::now();
        while ours_in_order(&items.borrow(), &written).len() < written.len()
            || has_text(&items.borrow(), &answer).is_none()
        {
            assert!(
                started.elapsed() < TIMEOUT,
                "never all of it, round {round}: {:?}",
                shown_in_order(&items.borrow())
            );
            timeline.paginate_backwards(20).await.unwrap();
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
        let shown = wait_for(&mut items, "all of it sent, opened again", |items| {
            written
                .iter()
                .map(|said| sent_as_shown(items, said))
                .collect::<Option<Vec<_>>>()
                .map(|ids| (ours_in_order(items, &written), ids))
        })
        .await;
        let (shown, ids) = shown;
        assert_eq!(shown, written, "opened again, round {round}");
        let held = held_in_order(&lab, &sjoerd, &room, &ids).await;
        let held: Vec<_> = held
            .iter()
            .map(|id| written[ids.iter().position(|sent| sent == id).unwrap()].clone())
            .collect();
        assert_eq!(held, written, "at the server, round {round}");
    }
}

/// Of `written`, those that `items` shows, in the order in which it shows them.
fn ours_in_order(items: &[TimelineItem], written: &[String]) -> Vec<String> {
    shown_in_order(items)
        .into_iter()
        .filter(|said| written.contains(said))
        .collect()
}

/// The event ID of the message that shows `words` (as `shown_in_order` has them), once it
/// has one.
fn sent_as_shown(items: &[TimelineItem], words: &str) -> Option<String> {
    items.iter().find_map(|item| match item {
        TimelineItem::Event {
            event_id: Some(id), ..
        } if shown_in_order(std::slice::from_ref(item)) == [words] => Some(id.clone()),
        _ => None,
    })
}

/// A room is opened at a message from long ago: that message is there at once with
/// what was said around it, and the rest comes as the reader moves, down to the latest.
#[tokio::test(flavor = "multi_thread")]
async fn a_room_is_opened_at_a_message_from_long_ago() {
    const SAID: usize = 150;
    let Some(lab) = lab_url() else { return };
    let dir = tempfile::tempdir().unwrap();
    let store = StoreConfig {
        base: dir.path().to_str().unwrap().to_owned(),
        key: None,
    };
    let run = common::run();
    let (gerda_name, hein_name) = (format!("gerda{run}"), format!("hein{run}"));
    register(&lab, &gerda_name, "gerda-secret-1").await;
    let hein_id = register(&lab, &hein_name, "hein-secret-1").await;
    let (gerda, _gerda_sub, _gerda_rooms) =
        syncing(&store, &lab, &gerda_name, "gerda-secret-1").await;
    let room = gerda
        .create_room(Some("Long talk"), &[hein_id.to_string()], false, None)
        .await
        .unwrap();
    let (on_gerda, mut gerda_items) = channel::<Vec<TimelineItem>>();
    let gerda_timeline = gerda.open_timeline(&room, on_gerda).await.unwrap();
    for n in 1..=SAID {
        gerda_timeline
            .send_text(&format!("word {n}"))
            .await
            .unwrap();
    }
    let early = wait_while_sending(&mut gerda_items, "all of it sent", |items| {
        is_sent(items, &format!("word {SAID}"))?;
        Some(message_and_thread(items, "word 20")?.0)
    })
    .await;

    // Hein comes later, and goes straight to a word from near the beginning.
    let (hein, _hein_sub, mut hein_rooms) =
        syncing(&store, &lab, &hein_name, "hein-secret-1").await;
    wait_for(&mut hein_rooms, "hein's invitation", |rooms| {
        find(rooms, &room).map(|_| ())
    })
    .await;
    hein.join_room(&room).await.unwrap();
    let (on_hein, mut hein_items) = channel::<Vec<TimelineItem>>();
    let there = hein.open_timeline_at(&room, &early, on_hein).await.unwrap();
    wait_for(&mut hein_items, "the word and its neighbours", |items| {
        has_text(items, "word 20")?;
        has_text(items, "word 15")?;
        has_text(items, "word 25")
    })
    .await;
    assert_eq!(
        has_text(&hein_items.borrow(), &format!("word {SAID}")),
        None
    );

    // Down to the latest, in steps; and up to the first.
    let mut steps = 0;
    while !there.paginate_forwards(40).await.unwrap() {
        steps += 1;
        assert!(steps < 20, "the latest was never reached");
    }
    wait_for(&mut hein_items, "the latest word", |items| {
        has_text(items, &format!("word {SAID}"))
    })
    .await;
    let mut steps = 0;
    while !there.paginate_backwards(40).await.unwrap() {
        steps += 1;
        assert!(steps < 20, "the start was never reached");
    }
    wait_for(&mut hein_items, "the first word", |items| {
        has_text(items, "word 1")
    })
    .await;
    // Nothing twice, and all in order.
    let words: Vec<String> = hein_items
        .borrow()
        .iter()
        .filter_map(|item| text_of(item).map(str::to_owned))
        .collect();
    let wanted: Vec<String> = (1..=SAID).map(|n| format!("word {n}")).collect();
    assert_eq!(words, wanted);
}

/// How many messages the room of the tests of going far back holds (`JUMP_SAID` changes it:
/// 2000 for a measurement); the one gone to is half way back, out of reach of the two pages
/// looked through first.
fn jump_said() -> usize {
    std::env::var("JUMP_SAID")
        .ok()
        .and_then(|n| n.parse().ok())
        .unwrap_or(300)
}

/// How long going to a message far back may take in the lab: the room opened around it, the
/// message among what it shows. About half a second as a rule; seconds on a busy machine.
const JUMP_WITHIN: Duration = Duration::from_secs(3);

/// How long the way back to the latest may take from there: the room as it goes on stayed
/// open meanwhile, and nothing is asked of the server.
const BACK_WITHIN: Duration = Duration::from_millis(500);

/// Sends `text` over the plain API and gives its event ID.
async fn api_say_id(
    http: &reqwest::Client,
    lab: &str,
    token: &str,
    room_id: &str,
    text: &str,
) -> String {
    let txn = format!(
        "jump-{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    );
    let answer: serde_json::Value = http
        .put(format!(
            "{lab}/_matrix/client/v3/rooms/{room_id}/send/m.room.message/{txn}"
        ))
        .bearer_auth(token)
        .json(&serde_json::json!({ "msgtype": "m.text", "body": text }))
        .send()
        .await
        .expect("lab server reachable")
        .json()
        .await
        .expect("a JSON answer");
    answer["event_id"].as_str().expect("an event ID").to_owned()
}

/// The requests that passed the proxy after the one numbered `since` (the sync's left out),
/// one per line with when it came, in milliseconds after the proxy started, and how long the
/// server took: what is the client's time and what the server's. And the number of the last.
async fn requests_since(proxy: &Proxy, since: u64) -> (u64, String) {
    let passed = proxy.log(&serde_json::json!({ "since": since })).await;
    let last = passed.last().map_or(since, |p| p.id);
    let lines = passed
        .iter()
        .filter(|p| !p.path.contains("/sync"))
        .map(|p| {
            format!(
                "    {:>7} ms  {:>5} ms  {} {} -> {:?}",
                p.at,
                p.ms.unwrap_or(0),
                p.method,
                p.path.split('?').next().unwrap_or(&p.path),
                p.status
            )
        })
        .collect::<Vec<_>>()
        .join("\n");
    (last, lines)
}

/// Going to a message far back in a long room, as a link to it takes the apps there, and back
/// to the latest: timed, with every request of the reader's (`requests_since`). As the apps
/// do it: two pages further back are looked through first; the message not there, the room is
/// opened around it (`/context`) beside the room as it goes on, which stays open, and is the
/// way back. Each took some twelve seconds in the web app before (December 2026), where the
/// room as it goes on was closed for the part around the message and opened anew after it.
#[allow(clippy::too_many_lines)] // one story, told in order
async fn going_far_back_and_back(encrypted: bool) {
    let said = jump_said();
    let Some(lab) = lab_url() else { return };
    let proxy = Proxy::start(&lab);
    let dir = tempfile::tempdir().unwrap();
    let store = StoreConfig {
        base: dir.path().to_str().unwrap().to_owned(),
        key: None,
    };
    let run = common::run();
    let kind = if encrypted { "e" } else { "p" };
    let (wim_name, xia_name) = (format!("jumpwim{kind}{run}"), format!("jumpxia{kind}{run}"));
    register(&lab, &wim_name, "wim-secret-1").await;
    let xia_id = register(&lab, &xia_name, "xia-secret-1").await;
    // Xia reads through the proxy, which times every request of hers.
    let (xia, _xia_sub, mut xia_rooms) =
        syncing(&store, proxy.url(), &xia_name, "xia-secret-1").await;
    let started = std::time::Instant::now();
    let http = reqwest::Client::new();
    let wim_token = api_login(&lab, &wim_name, "wim-secret-1").await;
    // (Wim's own app, for an encrypted room: what he says there is encrypted for xia.)
    let mut wim = None;
    let (room, target, latest) = if encrypted {
        let (app, sub, _rooms) = syncing(&store, &lab, &wim_name, "wim-secret-1").await;
        let room = app
            .create_room(Some("Long and secret"), &[xia_id.to_string()], true, None)
            .await
            .unwrap();
        wait_for(&mut xia_rooms, "xia's invitation", |rooms| {
            find(rooms, &room).map(|_| ())
        })
        .await;
        xia.join_room(&room).await.unwrap();
        wait_until_known(&app, &xia).await;
        let (on_wim, mut wim_items) = channel::<Vec<TimelineItem>>();
        let timeline = app.open_timeline(&room, on_wim).await.unwrap();
        for n in 1..=said {
            timeline.send_text(&format!("line {n}")).await.unwrap();
        }
        let target_text = format!("line {}", said / 2);
        let (target, latest) = wait_while_sending(&mut wim_items, "all of it sent", |items| {
            is_sent(items, &format!("line {said}"))?;
            Some((
                event_id_of(items, &target_text)?,
                event_id_of(items, &format!("line {said}"))?,
            ))
        })
        .await;
        wim = Some((app, sub, timeline, wim_items));
        (room, target, latest)
    } else {
        let xia_token = api_login(&lab, &xia_name, "xia-secret-1").await;
        let created: serde_json::Value = http
            .post(format!("{lab}/_matrix/client/v3/createRoom"))
            .bearer_auth(&wim_token)
            .json(&serde_json::json!({
                "name": "Long and open", "preset": "private_chat", "invite": [xia_id],
            }))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        let room = created["room_id"].as_str().unwrap().to_owned();
        api_join(&lab, &xia_token, &room).await;
        let (mut target, mut latest) = (String::new(), String::new());
        for n in 1..=said {
            let id = api_say_id(&http, &lab, &wim_token, &room, &format!("line {n}")).await;
            if n == said / 2 {
                target = id;
            } else if n == said {
                latest = id;
            }
        }
        (room, target, latest)
    };
    eprintln!(
        "{:>6} ms  {said} messages said",
        started.elapsed().as_millis()
    );

    // Xia has the room open at its latest.
    let last_line = format!("line {said}");
    let target_line = format!("line {}", said / 2);
    let (on_live, mut live_items) = channel::<Vec<TimelineItem>>();
    let live = xia.open_timeline(&room, on_live).await.unwrap();
    wait_for(&mut live_items, "the latest, at xia", |items| {
        has_text(items, &last_line)
    })
    .await;
    // (What opening brought settles first.)
    tokio::time::sleep(Duration::from_secs(2)).await;
    let (mut since, _) = requests_since(&proxy, 0).await;

    // The apps look among what is at hand first: two pages further back.
    let began = std::time::Instant::now();
    for page in 1..=2 {
        let step = std::time::Instant::now();
        live.paginate_backwards(30).await.unwrap();
        eprintln!(
            "AT HAND {kind}: page {page} back in {} ms",
            step.elapsed().as_millis()
        );
    }
    let (now, requests) = requests_since(&proxy, since).await;
    since = now;
    eprintln!(
        "AT HAND {kind}: two pages in {} ms\n{requests}",
        began.elapsed().as_millis()
    );
    assert_eq!(has_text(&live_items.borrow(), &target_line), None);

    // Not there: the room is opened around the message, the room as it goes on still open.
    let began = std::time::Instant::now();
    let (on_at, mut at_items) = channel::<Vec<TimelineItem>>();
    let at = xia.open_timeline_at(&room, &target, on_at).await.unwrap();
    let opened = began.elapsed();
    let target_item = wait_within(TIMEOUT, &mut at_items, "the message far back", |items| {
        sent_message(items, &target_line)
    })
    .await;
    let there = began.elapsed();
    let (now, requests) = requests_since(&proxy, since).await;
    since = now;
    eprintln!(
        "JUMP {kind}: opened around the message in {} ms, shown in {} ms\n{requests}",
        opened.as_millis(),
        there.as_millis()
    );
    assert_eq!(
        event_id_of(&at_items.borrow(), &target_line),
        Some(target.clone())
    );
    assert!(
        there < JUMP_WITHIN,
        "going to the message far back took {there:?}"
    );

    // Something new is said meanwhile: the room as it goes on has it, the part around the old
    // message does not (it comes there as the reader moves down to it).
    let new_line = format!("line {}", said + 1);
    match &wim {
        Some((_, _, timeline, _)) => timeline.send_text(&new_line).await.unwrap(),
        None => {
            api_say_id(&http, &lab, &wim_token, &room, &new_line).await;
        }
    }
    wait_for(&mut live_items, "the new line, at the latest", |items| {
        has_text(items, &new_line)
    })
    .await;
    assert_eq!(has_text(&at_items.borrow(), &new_line), None);

    // Xia answers the old message from there. The room as it goes on has the answer with what
    // it answers, which it does not hold: loaded for it (in the app the reader is taken to the
    // latest as she sends, where the answer must not stand as one to "an earlier message").
    let step = std::time::Instant::now();
    at.send_reply(&target_item, "an answer far back", &[])
        .await
        .unwrap();
    wait_for(
        &mut live_items,
        "the answer at the latest, with what it answers",
        |items| {
            items.iter().find_map(|item| match item {
                TimelineItem::Event {
                    reply_to: Some(quoted),
                    ..
                } if text_of(item) == Some("an answer far back")
                    && quoted.text.as_deref() == Some(target_line.as_str()) =>
                {
                    Some(())
                }
                _ => None,
            })
        },
    )
    .await;
    eprintln!(
        "ANSWER {kind}: at the latest with what it answers in {} ms",
        step.elapsed().as_millis()
    );

    // Back to the latest: there as it was, with what came meanwhile and what was loaded.
    let began = std::time::Instant::now();
    drop(at);
    let shown = live_items.borrow_and_update().clone();
    let back = began.elapsed();
    assert_eq!(event_id_of(&shown, &last_line), Some(latest));
    assert!(has_text(&shown, &new_line).is_some());
    assert!(has_text(&shown, &format!("line {}", said - 40)).is_some());
    let step = std::time::Instant::now();
    live.paginate_backwards(30).await.unwrap();
    let (now, requests) = requests_since(&proxy, since).await;
    since = now;
    eprintln!(
        "BACK {kind}: the latest in {} µs, {} items; a page further back in {} ms\n{requests}",
        back.as_micros(),
        shown.len(),
        step.elapsed().as_millis()
    );
    assert!(back < BACK_WITHIN, "going back to the latest took {back:?}");

    // For comparison, what the apps did before: the room as it goes on opened anew.
    let began = std::time::Instant::now();
    let (on_anew, mut anew_items) = channel::<Vec<TimelineItem>>();
    let anew = xia.open_timeline(&room, on_anew).await.unwrap();
    let opened = began.elapsed();
    wait_for(&mut anew_items, "the latest, opened anew", |items| {
        has_text(items, &new_line)
    })
    .await;
    let (_, requests) = requests_since(&proxy, since).await;
    eprintln!(
        "ANEW {kind}: opened in {} ms, the latest shown in {} ms\n{requests}",
        opened.as_millis(),
        began.elapsed().as_millis()
    );
    drop((anew, live));
}

/// A message far back in a long room is gone to quickly, as a link to it takes the reader
/// there, and the latest is back at once: in a room that is not encrypted.
#[tokio::test(flavor = "multi_thread")]
async fn a_message_far_back_is_gone_to_quickly() {
    Box::pin(going_far_back_and_back(false)).await;
}

/// As above, in an encrypted room, whose messages are decrypted as they come.
#[tokio::test(flavor = "multi_thread")]
async fn a_message_far_back_is_gone_to_quickly_encrypted() {
    Box::pin(going_far_back_and_back(true)).await;
}

/// The list that `batches` of changes make, from nothing (`App::open_timeline_changes`).
fn made_by(batches: &[Vec<TimelineChange>]) -> Vec<TimelineItem> {
    let mut list = Vec::new();
    for change in batches.iter().flatten() {
        assert!(
            change.clone().apply_to(&mut list),
            "{change:?} does not fit a list of {}",
            list.len()
        );
    }
    list
}

/// The conversation on screen is told what changed, not the whole list every time
/// (`open_timeline_changes`). In a long conversation, read back to its start, a message
/// that comes in is a change or two, not the whole list again; the changes make the room as
/// it is, in order; and the whole list comes again when asked for (`resend`).
#[tokio::test(flavor = "multi_thread")]
#[allow(clippy::too_many_lines)] // one story, told in order
async fn a_long_conversation_is_told_what_changed() {
    const SAID: usize = 120;
    let Some(lab) = lab_url() else { return };
    let dir = tempfile::tempdir().unwrap();
    let store = StoreConfig {
        base: dir.path().to_str().unwrap().to_owned(),
        key: None,
    };
    let run = common::run();
    let (anke_name, bram_name) = (format!("changeanke{run}"), format!("changebram{run}"));
    register(&lab, &anke_name, "anke-secret-1").await;
    let bram = register(&lab, &bram_name, "bram-secret-1").await;
    let anke_token = api_login(&lab, &anke_name, "anke-secret-1").await;
    let bram_token = api_login(&lab, &bram_name, "bram-secret-1").await;
    // A room of the two with a long past, all over the plain API.
    let created: serde_json::Value = reqwest::Client::new()
        .post(format!("{lab}/_matrix/client/v3/createRoom"))
        .bearer_auth(&anke_token)
        .json(&serde_json::json!({"name": "Long", "preset": "private_chat", "invite": [bram]}))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let room = created["room_id"].as_str().unwrap().to_owned();
    api_join(&lab, &bram_token, &room).await;
    for n in 1..=SAID {
        api_say(&lab, &anke_token, &room, &format!("line {n}")).await;
    }

    let (bram, _bram_sub, mut bram_rooms) =
        syncing(&store, &lab, &bram_name, "bram-secret-1").await;
    wait_for(&mut bram_rooms, "the room at bram", |rooms| {
        find(rooms, &room).map(|_| ())
    })
    .await;
    let (on_changes, mut batches) = collecting::<Vec<TimelineChange>>();
    let timeline = bram.open_timeline_changes(&room, on_changes).await.unwrap();
    wait_for(&mut batches, "the latest line", |batches| {
        has_text(&made_by(batches), &format!("line {SAID}"))
    })
    .await;
    assert!(
        matches!(
            batches.borrow()[0].as_slice(),
            [TimelineChange::Reset { .. }]
        ),
        "the first is not the whole list: {:?}",
        batches.borrow()[0]
    );
    let mut steps = 0;
    while !timeline.paginate_backwards(50).await.unwrap() {
        steps += 1;
        assert!(steps < 20, "the start was never reached");
    }
    wait_for(&mut batches, "the first line", |batches| {
        has_text(&made_by(batches), "line 1")
    })
    .await;
    // Until nothing more comes for a while: what was loaded settles.
    let quiet = Duration::from_secs(2);
    let started = std::time::Instant::now();
    while tokio::time::timeout(quiet, batches.changed()).await.is_ok() {
        assert!(started.elapsed() < TIMEOUT, "the timeline never settled");
    }
    let (before, length) = {
        let batches = batches.borrow_and_update();
        (batches.len(), made_by(&batches).len())
    };
    assert!(length > SAID, "only {length} items");

    // One more line, in a list of more than a hundred items.
    let next = format!("line {}", SAID + 1);
    api_say(&lab, &anke_token, &room, &next).await;
    let list = wait_for(&mut batches, "the line that came in", |batches| {
        let list = made_by(batches);
        has_text(&list, &next).map(|()| list)
    })
    .await;
    let live: Vec<TimelineChange> = batches.borrow()[before..].concat();
    let named: usize = live
        .iter()
        .map(|change| match change {
            TimelineChange::Reset { items } | TimelineChange::Insert { items, .. } => items.len(),
            TimelineChange::Remove { count, .. } => usize::try_from(*count).unwrap(),
            TimelineChange::Set { .. } => 1,
        })
        .sum();
    eprintln!(
        "{} items; the line came as {} changes naming {named} items",
        list.len(),
        live.len()
    );
    assert!(
        !live
            .iter()
            .any(|change| matches!(change, TimelineChange::Reset { .. })),
        "the whole list again: {live:?}"
    );
    assert!(named <= 6, "{named} items for one line: {live:?}");
    // (A day may have begun meanwhile, with a divider of its own.)
    assert!(
        (length + 1..=length + 2).contains(&list.len()),
        "{length} items before, {} after",
        list.len()
    );
    let lines: Vec<String> = list
        .iter()
        .filter_map(|item| text_of(item).map(str::to_owned))
        .collect();
    let wanted: Vec<String> = (1..=SAID + 1).map(|n| format!("line {n}")).collect();
    assert_eq!(lines, wanted);

    // The whole list again, when asked for.
    let asked = batches.borrow_and_update().len();
    timeline.resend();
    let again = wait_for(&mut batches, "the whole list again", |batches| {
        batches[asked..]
            .iter()
            .find_map(|batch| match batch.as_slice() {
                [TimelineChange::Reset { items }] => Some(items.clone()),
                _ => None,
            })
    })
    .await;
    assert_eq!(again, made_by(&batches.borrow()[..asked]));
}

/// The texts of the messages in `items`, in order.
fn texts_of(items: &[TimelineItem]) -> Vec<String> {
    items
        .iter()
        .filter_map(|item| text_of(item).map(str::to_owned))
        .collect()
}

/// A room opened from the list, paged back to its start: the paging stops there, and what it
/// brought is in order all the way. The list's answer brought the newest message with a gap
/// before it, the room's own subscription its newest twenty with another gap before those,
/// and the first gap was left before the second with nothing between them. Paging back went
/// on after the start over that first gap: the whole room a second time, the user's own
/// messages put before the room's start on the way ("line 1" to "line 39" above "the oldest
/// thing said", which stood between "line 39" and "line 40"), on both lab servers (the web's
/// "scrolling back goes on past a stretch of history that has nothing to show", 2026-12-03).
/// A stretch of changes to the room with nothing to show lies between the oldest thing said
/// and the talk, as in that test, and all of it is the user's own, which the SDK does not
/// take for known when it comes again.
#[tokio::test(flavor = "multi_thread")]
async fn paging_back_a_room_opened_from_the_list_stops_at_its_start() {
    let Some(lab) = lab_url() else { return };
    let dir = tempfile::tempdir().unwrap();
    let store = StoreConfig {
        base: dir.path().to_str().unwrap().to_owned(),
        key: None,
    };
    let name = format!("depthann{}", common::run());
    register(&lab, &name, "ann-secret-1").await;
    let token = api_login(&lab, &name, "ann-secret-1").await;
    let created: serde_json::Value = reqwest::Client::new()
        .post(format!("{lab}/_matrix/client/v3/createRoom"))
        .bearer_auth(&token)
        .json(&serde_json::json!({ "name": "Depth" }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let room = created["room_id"].as_str().unwrap().to_owned();
    api_say(&lab, &token, &room, "the oldest thing said").await;
    for n in 0..80 {
        let response = reqwest::Client::new()
            .put(format!(
                "{lab}/_matrix/client/v3/rooms/{room}/state/org.example.noise/{n}"
            ))
            .bearer_auth(&token)
            .json(&serde_json::json!({ "n": n }))
            .send()
            .await
            .unwrap();
        assert!(
            response.status().is_success(),
            "noise: {}",
            response.status()
        );
    }
    for n in 1..=40 {
        api_say(&lab, &token, &room, &format!("line {n}")).await;
    }

    let (ann, _ann_sub, mut ann_rooms) = syncing(&store, &lab, &name, "ann-secret-1").await;
    wait_for(&mut ann_rooms, "the room at ann", |rooms| {
        find(rooms, &room).map(|_| ())
    })
    .await;
    let (on_items, mut items) = channel::<Vec<TimelineItem>>();
    let timeline = ann.open_timeline(&room, on_items).await.unwrap();
    wait_for(&mut items, "the latest line", |items| {
        has_text(items, "line 40")
    })
    .await;

    let mut wanted = vec!["the oldest thing said".to_owned()];
    wanted.extend((1..=40).map(|n| format!("line {n}")));
    let in_order = |shown: &[String]| {
        let place = |text: &String| wanted.iter().position(|w| w == text);
        shown
            .iter()
            .map(place)
            .collect::<Option<Vec<_>>>()
            .is_some_and(|at| at.is_sorted())
    };
    let mut steps = 0;
    let mut after_the_oldest = 0;
    loop {
        let at_start = timeline.paginate_backwards(20).await.unwrap();
        // (What a page brought shows a moment after it is done.)
        tokio::time::sleep(Duration::from_millis(300)).await;
        let shown = texts_of(&items.borrow());
        assert!(
            in_order(&shown),
            "out of order after {steps} pages: {shown:?}"
        );
        if at_start {
            break;
        }
        if shown.iter().any(|text| text == "the oldest thing said") {
            after_the_oldest += 1;
            assert!(
                after_the_oldest < 2,
                "the start was held, but paging back went on: {shown:?}"
            );
        }
        steps += 1;
        assert!(steps < 20, "the start was never reached");
    }
    wait_for(&mut items, "the whole room, once and in order", |items| {
        (texts_of(items) == wanted).then_some(())
    })
    .await;
}

/// Paging back after restarts goes over the empty chunks that the device's history gets when
/// what it held comes again. Ann's device holds the newest of a room's messages, is closed
/// while thirty more are said, and after a restart holds the newest of those, with a gap
/// before them; after another restart only the newest chunk is loaded from the store. Paging
/// back from there brings again from the server what the device held: the SDK takes it out of
/// its old place, which leaves a chunk with nothing in it in the store (its log says
/// "reloaded chunk from disk (0 items)", on both lab servers). A back-pagination that
/// reloaded such a chunk said it brought nothing without being at the start, so that a caller
/// could stop there (matrix-sdk before 0.21.0; #7620 skips them). Smaltino's callers ask
/// again, so this passed without the skip too (tried on 0.21.0 with it taken out). The whole
/// room is there once and in order, and paging back stops at its start.
///
/// The device is put away each time only once it has filled the gap before what is unread
/// (`unread_gaps.rs`), the page back that follows the limited answer a start brings: the
/// page of the first restart is what takes "line 30" out of its chunk. Put away while that
/// page was on its way, the closed device's event cache wrote it to the store a moment after
/// the restarted one had loaded the room's newest chunk from there, and the restarted one's
/// first page back failed with `CannotConnectTwoChunks` (that chunk's place in the store was
/// no longer what it had loaded). Under the whole lab program's load the page took long
/// enough for that on the lab Synapse in seven runs of ten (2026-12-20). Two clients that
/// write one store at the same time are not something the SDK allows for: its lock between
/// processes tells them apart by their holder's name, and both are the app. An app that
/// starts again is a new process, and the page dies with the old one.
#[tokio::test(flavor = "multi_thread")]
#[allow(clippy::too_many_lines)] // one story, told in order
async fn paging_back_after_restarts_goes_over_chunks_left_empty() {
    let Some(lab) = lab_url() else { return };
    let dir = tempfile::tempdir().unwrap();
    let store = StoreConfig {
        base: dir.path().to_str().unwrap().to_owned(),
        key: None,
    };
    let run = common::run();
    let (ann_name, bob_name) = (format!("chunkann{run}"), format!("chunkbob{run}"));
    let ann = register(&lab, &ann_name, "ann-secret-1").await;
    register(&lab, &bob_name, "bob-secret-1").await;
    let ann_token = api_login(&lab, &ann_name, "ann-secret-1").await;
    let bob_token = api_login(&lab, &bob_name, "bob-secret-1").await;
    let created: serde_json::Value = reqwest::Client::new()
        .post(format!("{lab}/_matrix/client/v3/createRoom"))
        .bearer_auth(&bob_token)
        .json(&serde_json::json!({ "name": "Chunks", "preset": "private_chat", "invite": [ann] }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let room = created["room_id"].as_str().unwrap().to_owned();
    api_join(&lab, &ann_token, &room).await;
    let latest_is = |rooms: &[RoomSummary], text: &str| {
        find(rooms, &room)
            .and_then(|r| r.latest.as_ref())
            .filter(|latest| latest.text == text)
            .map(|_| ())
    };

    // The newest of thirty, alone, from the list.
    for n in 1..=30 {
        api_say(&lab, &bob_token, &room, &format!("line {n}")).await;
    }
    let (app, sub, mut rooms) = syncing(&store, &lab, &ann_name, "ann-secret-1").await;
    wait_for(&mut rooms, "line 30 in the list", |rooms| {
        latest_is(rooms, "line 30")
    })
    .await;
    gap_before_unread_filled(&app, "the gap after the sign-in filled").await;
    let session = put_away(app, sub).await;

    // Thirty more while closed: after a restart the newest of those, alone, after a gap.
    for n in 31..=60 {
        api_say(&lab, &bob_token, &room, &format!("line {n}")).await;
    }
    let app = App::restore(session, None).await.unwrap();
    let (on_rooms, mut rooms) = channel::<Vec<RoomSummary>>();
    let sub = app.subscribe_rooms(Box::new(move |list| on_rooms(list.rooms)));
    app.start_sync().await;
    wait_for(&mut rooms, "line 60 in the list", |rooms| {
        latest_is(rooms, "line 60")
    })
    .await;
    gap_before_unread_filled(&app, "the gap after the restart filled").await;
    let session = put_away(app, sub).await;

    // Once more, so that only the newest chunk is loaded from the store.
    let app = App::restore(session, None).await.unwrap();
    let (on_rooms, mut rooms) = channel::<Vec<RoomSummary>>();
    let _sub = app.subscribe_rooms(Box::new(move |list| on_rooms(list.rooms)));
    app.start_sync().await;
    wait_for(&mut rooms, "the room after the second restart", |rooms| {
        latest_is(rooms, "line 60")
    })
    .await;
    let (on_items, mut items) = channel::<Vec<TimelineItem>>();
    let timeline = app.open_timeline(&room, on_items).await.unwrap();
    wait_for(&mut items, "the latest line", |items| {
        has_text(items, "line 60")
    })
    .await;

    let wanted: Vec<String> = (1..=60).map(|n| format!("line {n}")).collect();
    let in_order = |shown: &[String]| {
        let place = |text: &String| wanted.iter().position(|w| w == text);
        shown
            .iter()
            .map(place)
            .collect::<Option<Vec<_>>>()
            .is_some_and(|at| at.windows(2).all(|pair| pair[0] < pair[1]))
    };
    let mut steps = 0;
    loop {
        let at_start = timeline.paginate_backwards(20).await.unwrap();
        // (What a page brought shows a moment after it is done.)
        tokio::time::sleep(Duration::from_millis(300)).await;
        let shown = texts_of(&items.borrow());
        assert!(
            in_order(&shown),
            "out of order, or twice, after {steps} pages: {shown:?}"
        );
        if at_start {
            break;
        }
        steps += 1;
        assert!(steps < 20, "the start was never reached: {shown:?}");
    }
    wait_for(&mut items, "the whole room, once and in order", |items| {
        (texts_of(items) == wanted).then_some(())
    })
    .await;
}

/// An app put away writes nothing to its store after `App::put_away` has returned: what it
/// had under way is written before, or not at all. Ann's device fills the gap before what is
/// unread as it signs in (`unread_gaps.rs`), and the page it asks for is held at the lab
/// proxy while the device is put away. Let go of half a second later, the page is in the
/// store when `put_away` returns. After a restart, with thirty more said while closed, the
/// next page is held longer than a put away waits for it: the device is put away without it,
/// and when it comes, its write is refused. Before, the device was only dropped, and the
/// SDK's task that asked for the page wrote it to the store when it came, beside a device
/// restored on the store (`paging_back_after_restarts_goes_over_chunks_left_empty`,
/// 2026-12-20). In the end the room reads back to its start, once and in order.
#[tokio::test(flavor = "multi_thread")]
#[allow(clippy::too_many_lines)] // one story, told in order
async fn an_app_put_away_writes_nothing_to_its_store_after() {
    let Some(lab) = lab_url() else { return };
    let dir = tempfile::tempdir().unwrap();
    let store = StoreConfig {
        base: dir.path().to_str().unwrap().to_owned(),
        key: None,
    };
    let run = common::run();
    let (ann_name, bob_name) = (format!("awayann{run}"), format!("awaybob{run}"));
    let ann = register(&lab, &ann_name, "ann-secret-1").await;
    register(&lab, &bob_name, "bob-secret-1").await;
    let ann_token = api_login(&lab, &ann_name, "ann-secret-1").await;
    let bob_token = api_login(&lab, &bob_name, "bob-secret-1").await;
    let created: serde_json::Value = reqwest::Client::new()
        .post(format!("{lab}/_matrix/client/v3/createRoom"))
        .bearer_auth(&bob_token)
        .json(&serde_json::json!({ "name": "Away", "preset": "private_chat", "invite": [ann] }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let room = created["room_id"].as_str().unwrap().to_owned();
    api_join(&lab, &ann_token, &room).await;
    let latest_is = |rooms: &[RoomSummary], text: &str| {
        find(rooms, &room)
            .and_then(|r| r.latest.as_ref())
            .filter(|latest| latest.text == text)
            .map(|_| ())
    };
    for n in 1..=30 {
        api_say(&lab, &bob_token, &room, &format!("line {n}")).await;
    }

    // Ann through the proxy, which holds the pages her device asks for.
    let proxy = Proxy::start(&lab);
    let pages = serde_json::json!({ "path": "/messages" });
    let one_held = |passed: &[Passed]| passed.iter().any(|p| p.state == "held").then_some(());
    let hold = proxy
        .add(&serde_json::json!({ "action": "hold", "path": "/messages" }))
        .await;
    let (app, sub, mut rooms) = syncing(&store, proxy.url(), &ann_name, "ann-secret-1").await;
    wait_for(&mut rooms, "line 30 in the list", |rooms| {
        latest_is(rooms, "line 30")
    })
    .await;
    proxy
        .wait_for("the page that fills the gap, held", &pages, one_held)
        .await;
    let dir_of_store = app.session().store.clone();
    let (in_store, at_return) = {
        let room = room.clone();
        let putting = tokio::spawn(async move {
            let session = put_away(app, sub).await;
            let at_return = events_in_store(&session.store, &room).await;
            (session, at_return)
        });
        tokio::time::sleep(Duration::from_millis(500)).await;
        proxy.remove(hold).await;
        let (session, at_return) = putting.await.unwrap();
        assert_eq!(session.store, dir_of_store);
        (session, at_return)
    };
    // (What the page brings is written a moment after it came, if at all.)
    tokio::time::sleep(Duration::from_secs(2)).await;
    let later = events_in_store(&in_store.store, &room).await;
    eprintln!("after the first put away: {at_return} events in the store, {later} later");
    assert_eq!(
        later, at_return,
        "the store was written after put_away returned"
    );
    assert!(
        at_return > 2,
        "the page was not written before put_away returned"
    );

    // Thirty more while closed; the page after the restart is held past the put away.
    for n in 31..=60 {
        api_say(&lab, &bob_token, &room, &format!("line {n}")).await;
    }
    let hold = proxy
        .add(&serde_json::json!({ "action": "hold", "path": "/messages" }))
        .await;
    let since = proxy.log(&pages).await.len();
    let app = App::restore(in_store, None).await.unwrap();
    let (on_rooms, mut rooms) = channel::<Vec<RoomSummary>>();
    let sub = app.subscribe_rooms(Box::new(move |list| on_rooms(list.rooms)));
    app.start_sync().await;
    wait_for(&mut rooms, "line 60 in the list", |rooms| {
        latest_is(rooms, "line 60")
    })
    .await;
    proxy
        .wait_for("the page after the restart, held", &pages, |passed| {
            one_held(&passed[since.min(passed.len())..])
        })
        .await;
    let session = put_away(app, sub).await;
    let at_return = events_in_store(&session.store, &room).await;
    proxy.remove(hold).await;
    proxy
        .wait_for("the page let go of", &pages, |passed| {
            passed.iter().all(|p| p.state != "held").then_some(())
        })
        .await;
    tokio::time::sleep(Duration::from_secs(2)).await;
    let later = events_in_store(&session.store, &room).await;
    eprintln!("after the second put away: {at_return} events in the store, {later} later");
    assert_eq!(
        later, at_return,
        "the store was written after put_away returned"
    );

    // The room, read back from the store and the server, is all there, once and in order.
    let app = App::restore(session, None).await.unwrap();
    let (on_rooms, mut rooms) = channel::<Vec<RoomSummary>>();
    let _sub = app.subscribe_rooms(Box::new(move |list| on_rooms(list.rooms)));
    app.start_sync().await;
    wait_for(&mut rooms, "the room after the second restart", |rooms| {
        latest_is(rooms, "line 60")
    })
    .await;
    let (on_items, mut items) = channel::<Vec<TimelineItem>>();
    let timeline = app.open_timeline(&room, on_items).await.unwrap();
    let mut steps = 0;
    while !timeline.paginate_backwards(20).await.unwrap() {
        steps += 1;
        assert!(steps < 20, "the start was never reached");
    }
    let wanted: Vec<String> = (1..=60).map(|n| format!("line {n}")).collect();
    wait_for(&mut items, "the whole room, once and in order", |items| {
        (texts_of(items) == wanted).then_some(())
    })
    .await;
}

/// The conversation on screen, read back to its start, keeps what it holds, and the place the
/// reader is at, through a burst of messages: sixty that come between two answers of the
/// sync, of which the room's subscription brings the newest twenty, and says "limited". The
/// SDK let go of all it held of the room but those twenty, and the conversation showed them
/// alone, from the start (`full_rooms.rs`; seen in the web's tail window test,
/// 2026-12-03). Now the event cache of a room that is open keeps what it holds, and fills
/// the hole between that and the twenty from the server. Here the reader's sync answer is
/// held back at the lab proxy while the burst is sent, as on a slow device.
#[tokio::test(flavor = "multi_thread")]
#[allow(clippy::too_many_lines)] // one story, told in order
async fn a_burst_into_the_open_conversation_keeps_the_readers_place() {
    const SAID: usize = 100;
    const BURST: usize = 60;
    let Some(lab) = lab_url() else { return };
    let proxy = Proxy::start(&lab);
    let dir = tempfile::tempdir().unwrap();
    let store = StoreConfig {
        base: dir.path().to_str().unwrap().to_owned(),
        key: None,
    };
    let run = common::run();
    let (anke_name, bram_name) = (format!("burstanke{run}"), format!("burstbram{run}"));
    register(&lab, &anke_name, "anke-secret-1").await;
    let bram = register(&lab, &bram_name, "bram-secret-1").await;
    let anke_token = api_login(&lab, &anke_name, "anke-secret-1").await;
    let bram_token = api_login(&lab, &bram_name, "bram-secret-1").await;
    let created: serde_json::Value = reqwest::Client::new()
        .post(format!("{lab}/_matrix/client/v3/createRoom"))
        .bearer_auth(&anke_token)
        .json(&serde_json::json!({"name": "Burst", "preset": "private_chat", "invite": [bram]}))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let room = created["room_id"].as_str().unwrap().to_owned();
    api_join(&lab, &bram_token, &room).await;
    for n in 1..=SAID {
        api_say(&lab, &anke_token, &room, &format!("line {n}")).await;
    }

    // Bram, through the proxy, reads the conversation back to its start.
    let (bram, _bram_sub, mut bram_rooms) =
        syncing(&store, proxy.url(), &bram_name, "bram-secret-1").await;
    wait_for(&mut bram_rooms, "the room at bram", |rooms| {
        find(rooms, &room).map(|_| ())
    })
    .await;
    let (on_changes, mut batches) = collecting::<Vec<TimelineChange>>();
    let timeline = bram.open_timeline_changes(&room, on_changes).await.unwrap();
    wait_for(&mut batches, "the latest line", |batches| {
        has_text(&made_by(batches), &format!("line {SAID}"))
    })
    .await;
    let mut steps = 0;
    while !timeline.paginate_backwards(50).await.unwrap() {
        steps += 1;
        assert!(steps < 20, "the start was never reached");
    }
    wait_for(&mut batches, "the first line", |batches| {
        has_text(&made_by(batches), "line 1")
    })
    .await;
    // Until nothing more comes for a while: what was loaded settles.
    let quiet = Duration::from_secs(2);
    let started = std::time::Instant::now();
    while tokio::time::timeout(quiet, batches.changed()).await.is_ok() {
        assert!(started.elapsed() < TIMEOUT, "the timeline never settled");
    }
    let (before, read) = {
        let batches = batches.borrow_and_update();
        (batches.len(), made_by(&batches))
    };
    // The reader is up at "line 10": the interface keeps its place by that item.
    let id_of = |items: &[TimelineItem], text: &str| {
        items
            .iter()
            .find(|item| text_of(item) == Some(text))
            .map(|item| item.id().to_owned())
    };
    let anchor = id_of(&read, "line 10").expect("line 10 is shown");
    let lines: Vec<(String, String)> = (1..=SAID)
        .map(|n| format!("line {n}"))
        .map(|text| (id_of(&read, &text).expect("every line is shown"), text))
        .collect();

    // The burst. Bram's waiting sync request is answered at the first message of it, and
    // that answer is held at the proxy until the rest is sent: his next request is answered
    // with all the rest at once, the newest twenty of it, limited.
    let held = proxy
        .add(&serde_json::json!({
            "action": "hold", "path": "sync", "body": "\"lists\"",
            "token": common::token(&bram), "times": 1,
        }))
        .await;
    api_say(&lab, &anke_token, &room, "burst 1").await;
    proxy
        .wait_for(
            "bram's sync answer held",
            &serde_json::json!({ "path": "sync", "token": common::token(&bram) }),
            |passed| passed.iter().any(|p| p.rule == Some(held)).then_some(()),
        )
        .await;
    for n in 2..=BURST {
        api_say(&lab, &anke_token, &room, &format!("burst {n}")).await;
    }
    proxy.remove(held).await;

    let mut wanted: Vec<String> = (1..=SAID).map(|n| format!("line {n}")).collect();
    wanted.extend((1..=BURST).map(|n| format!("burst {n}")));
    let after = wait_for(
        &mut batches,
        "the whole burst, after what was read",
        |batches| {
            let list = made_by(batches);
            (texts_of(&list) == wanted).then_some(list)
        },
    )
    .await;
    // Nothing was let go of on the way: no change made the list anew, no line was taken
    // out, and each is the item it was, the reader's among them.
    let resets = batches.borrow()[before..]
        .iter()
        .flatten()
        .filter(|change| matches!(change, TimelineChange::Reset { .. }))
        .count();
    assert_eq!(resets, 0, "the list was made anew");
    assert_eq!(id_of(&after, "line 10").as_deref(), Some(anchor.as_str()));
    for (id, text) in &lines {
        assert_eq!(
            id_of(&after, text).as_ref(),
            Some(id),
            "{text} is another item now"
        );
    }
}

/// Back to a conversation left open while the device did not sync (the app put away), with
/// more in it than one answer of the sync brings: eighty messages in the night, after the
/// reader had read up to the last of thirty in the evening. What she had read stays as it
/// was, not made anew from the night's newest twenty, and the night comes in under the line
/// where she left, all of it at once: never its newest right under the line with a hole
/// between, which an app takes for the line seen (4 December 2026).
#[tokio::test(flavor = "multi_thread")]
async fn a_night_away_from_an_open_conversation_comes_in_whole_under_the_line() {
    let Some(lab) = lab_url() else { return };
    let dir = tempfile::tempdir().unwrap();
    let store = StoreConfig {
        base: dir.path().to_str().unwrap().to_owned(),
        key: None,
    };
    let run = common::run();
    // (Not "uma{run}": a_rebuilt_timeline_carries_on registers that name in the same binary.)
    let (bas_name, uma_name) = (format!("bas{run}"), format!("uba{run}"));
    register(&lab, &bas_name, "bas-secret-1").await;
    let uma_id = register(&lab, &uma_name, "uma-secret-1").await;
    let (bas, _bas_sub, _bas_rooms) = syncing(&store, &lab, &bas_name, "bas-secret-1").await;
    let (uma, _uma_sub, mut uma_rooms) = syncing(&store, &lab, &uma_name, "uma-secret-1").await;
    let room = bas
        .create_room(Some("Night watch"), &[uma_id.to_string()], false, None)
        .await
        .unwrap();
    wait_for(&mut uma_rooms, "uma's invitation", |rooms| {
        find(rooms, &room).map(|_| ())
    })
    .await;
    uma.join_room(&room).await.unwrap();
    let bas_token = token(&bas);
    for n in 1..=30 {
        api_say(&lab, &bas_token, &room, &format!("in the evening {n}")).await;
    }
    api_say(&lab, &bas_token, &room, "read before the night").await;
    let (on_uma, mut uma_seen) = collecting::<Vec<TimelineItem>>();
    let uma_timeline = uma.open_timeline(&room, on_uma).await.unwrap();
    let latest = |seen: &Vec<Vec<TimelineItem>>| seen.last().cloned().unwrap_or_default();
    let (read, _) = wait_for(&mut uma_seen, "the last of the evening", |seen| {
        message_and_thread(&latest(seen), "read before the night")
    })
    .await;
    uma_timeline.mark_as_read().await.unwrap();
    uma_timeline.mark_left_at(&read).await.unwrap();
    uma.pause().await.unwrap();
    let before = uma_seen.borrow().len();

    for n in 1..=80 {
        api_say(&lab, &bas_token, &room, &format!("in the night {n}")).await;
    }
    uma.resume().await.unwrap();
    let mut wanted = vec!["read before the night".to_owned(), "(new)".to_owned()];
    wanted.extend((1..=80).map(|n| format!("in the night {n}")));
    wait_for(&mut uma_seen, "the night under the line", |seen| {
        texts_and_new_line(&latest(seen))
            .ends_with(&wanted)
            .then_some(())
    })
    .await;
    // Every state of it on the way: what she had read stays, and under the line comes the
    // first of the night.
    let shown: Vec<Vec<String>> = uma_seen.borrow()[before..]
        .iter()
        .map(|items| texts_and_new_line(items))
        .collect();
    for said in &shown {
        assert!(
            said.iter().any(|text| text == "read before the night"),
            "what she had read let go of: {:?}",
            &said[..said.len().min(3)]
        );
        if let Some(line) = said.iter().position(|text| text == "(new)") {
            let under = said.get(line + 1).map(String::as_str);
            assert!(
                under.is_none_or(|under| under == "in the night 1"),
                "{under:?} right under the line: {:?}",
                &said[line.saturating_sub(2)..(line + 4).min(said.len())]
            );
        }
    }
    eprintln!("NOTED: the night came in {} updates", shown.len());
}

/// A room keeps messages pinned: who may change the room pins and unpins, and everyone
/// in it finds what is pinned, the latest pinned first.
#[tokio::test(flavor = "multi_thread")]
async fn messages_are_pinned_and_unpinned() {
    let Some(lab) = lab_url() else { return };
    let dir = tempfile::tempdir().unwrap();
    let store = StoreConfig {
        base: dir.path().to_str().unwrap().to_owned(),
        key: None,
    };
    let run = common::run();
    let (ilse_name, joop_name) = (format!("ilse{run}"), format!("joop{run}"));
    register(&lab, &ilse_name, "ilse-secret-1").await;
    let joop_id = register(&lab, &joop_name, "joop-secret-1").await;
    let (ilse, _ilse_sub, _ilse_rooms) = syncing(&store, &lab, &ilse_name, "ilse-secret-1").await;
    let (joop, _joop_sub, mut joop_rooms) =
        syncing(&store, &lab, &joop_name, "joop-secret-1").await;
    let room = ilse
        .create_room(Some("Kiln rules"), &[joop_id.to_string()], true, None)
        .await
        .unwrap();
    wait_for(&mut joop_rooms, "joop's invitation", |rooms| {
        find(rooms, &room).map(|_| ())
    })
    .await;
    joop.join_room(&room).await.unwrap();
    wait_until_known(&ilse, &joop).await;
    let (on_ilse, mut ilse_items) = channel::<Vec<TimelineItem>>();
    let ilse_timeline = ilse.open_timeline(&room, on_ilse).await.unwrap();
    let (on_joop, mut joop_items) = channel::<Vec<TimelineItem>>();
    let _joop_timeline = joop.open_timeline(&room, on_joop).await.unwrap();
    ilse_timeline.send_text("never open it hot").await.unwrap();
    ilse_timeline.send_text("sign the rota").await.unwrap();
    let (hot, rota) = wait_for(&mut ilse_items, "both rules sent", |items| {
        Some((
            message_and_thread(items, "never open it hot")?.0,
            message_and_thread(items, "sign the rota")?.0,
        ))
    })
    .await;
    wait_for(&mut joop_items, "the rules at joop", |items| {
        has_text(items, "sign the rota")
    })
    .await;

    // Nothing pinned yet. Ilse, whose room it is, may pin; a guest may not.
    let none = ilse.pins(&room).await.unwrap();
    assert!(none.may_change);
    assert_eq!(none.messages, []);
    assert!(!joop.pins(&room).await.unwrap().may_change);
    assert!(joop.set_pinned(&room, &hot, true).await.is_err());

    ilse.set_pinned(&room, &hot, true).await.unwrap();
    ilse.set_pinned(&room, &rota, true).await.unwrap();
    // Pinning what is pinned changes nothing.
    ilse.set_pinned(&room, &rota, true).await.unwrap();
    let pinned = ilse.pins(&room).await.unwrap().messages;
    let said: Vec<_> = pinned.iter().map(|p| p.text.as_deref()).collect();
    assert_eq!(said, [Some("sign the rota"), Some("never open it hot")]);
    assert_eq!(pinned[0].event_id, rota);
    assert_eq!(pinned[0].sender.as_deref(), Some(ilse_name.as_str()));
    assert!(pinned[0].timestamp.is_some());

    // Joop finds them too, in a moment, readable though the room is encrypted.
    let mut at_joop = Vec::new();
    for _ in 0..100 {
        at_joop = joop.pins(&room).await.unwrap().messages;
        if at_joop.len() == 2 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    let said: Vec<_> = at_joop.iter().map(|p| p.text.as_deref()).collect();
    assert_eq!(said, [Some("sign the rota"), Some("never open it hot")]);
    assert!(at_joop.iter().all(|p| !p.edited));

    pinned_and_corrected(&ilse, &joop, &ilse_timeline, &mut ilse_items, &room, &hot).await;

    ilse.set_pinned(&room, &rota, false).await.unwrap();
    let left = ilse.pins(&room).await.unwrap().messages;
    assert_eq!(left.len(), 1);
    assert_eq!(left[0].event_id, hot);

    pinned_on_a_fresh_device(&lab, &ilse, &ilse_name, &room, &hot, &rota).await;
}

/// Pins and unpins asked for at the same moment, as fast touches in an app can ask for
/// them: each writes the room's whole list of pins, as read from the server first, so one
/// that read the list before another had written it wrote that other change away (two of
/// three pins made at once were lost). One change of a room's pins at a time: all of them
/// hold, and an unpin asked for among pins keeps them.
#[tokio::test(flavor = "multi_thread")]
async fn pins_changed_at_the_same_moment_all_hold() {
    let Some(lab) = lab_url() else { return };
    let dir = tempfile::tempdir().unwrap();
    let store = StoreConfig {
        base: dir.path().to_str().unwrap().to_owned(),
        key: None,
    };
    let name = format!("wietske{}", common::run());
    register(&lab, &name, "wietske-secret-1").await;
    let (wietske, _sub, _rooms) = syncing(&store, &lab, &name, "wietske-secret-1").await;
    let room = wietske
        .create_room(Some("Glaze shelf"), &[], false, None)
        .await
        .unwrap();
    let (on_items, mut items) = channel::<Vec<TimelineItem>>();
    let timeline = wietske.open_timeline(&room, on_items).await.unwrap();
    let glazes = ["celadon", "tenmoku", "shino", "ash", "tin"];
    for glaze in glazes {
        timeline.send_text(glaze).await.unwrap();
    }
    let ids = wait_for(&mut items, "the glazes sent", |items| {
        glazes
            .iter()
            .map(|glaze| message_and_thread(items, glaze).map(|(id, _)| id))
            .collect::<Option<Vec<_>>>()
    })
    .await;
    let [celadon, tenmoku, shino, ash, tin] = <[String; 5]>::try_from(ids).unwrap();
    // What the server keeps, asked of it directly.
    let at_server = || async {
        let state: serde_json::Value = reqwest::Client::new()
            .get(format!(
                "{lab}/_matrix/client/v3/rooms/{room}/state/m.room.pinned_events"
            ))
            .bearer_auth(token(&wietske))
            .send()
            .await
            .expect("lab server reachable")
            .json()
            .await
            .unwrap();
        let mut pinned: Vec<String> = (state["pinned"].as_array().unwrap().iter())
            .map(|id| id.as_str().unwrap().to_owned())
            .collect();
        pinned.sort();
        pinned
    };
    let sorted = |mut ids: Vec<&String>| {
        ids.sort();
        ids.into_iter().cloned().collect::<Vec<_>>()
    };

    let (first, second, third) = tokio::join!(
        wietske.set_pinned(&room, &celadon, true),
        wietske.set_pinned(&room, &tenmoku, true),
        wietske.set_pinned(&room, &shino, true),
    );
    first.unwrap();
    second.unwrap();
    third.unwrap();
    assert_eq!(
        at_server().await,
        sorted(vec![&celadon, &tenmoku, &shino]),
        "three pins made at once"
    );

    let (first, second, third) = tokio::join!(
        wietske.set_pinned(&room, &tenmoku, false),
        wietske.set_pinned(&room, &ash, true),
        wietske.set_pinned(&room, &tin, true),
    );
    first.unwrap();
    second.unwrap();
    third.unwrap();
    let kept = sorted(vec![&celadon, &shino, &ash, &tin]);
    assert_eq!(at_server().await, kept, "an unpin among two pins");
    let listed: Vec<_> = (wietske.pins(&room).await.unwrap().messages)
        .into_iter()
        .map(|pinned| pinned.event_id)
        .collect();
    assert_eq!(
        sorted(listed.iter().collect()),
        kept,
        "and so in the list: {listed:?}"
    );
}

/// A pinned message that its sender corrects is listed as it reads now, marked as
/// corrected, as the conversation has it: at the sender and at someone else. At the sender as soon as the
/// conversation shows the correction, while it may still be on its way to the server (the
/// web's list, asked again then, kept the old words on Synapse, 2026-12-03). `hot` is
/// pinned; so is "sign the rota", which stays as it was.
async fn pinned_and_corrected(
    ilse: &App,
    joop: &App,
    ilse_timeline: &smaltino_core::TimelineHandle,
    ilse_items: &mut watch::Receiver<Vec<TimelineItem>>,
    room: &str,
    hot: &str,
) {
    let item = (ilse_items.borrow().iter())
        .find_map(|item| match item {
            TimelineItem::Event {
                id,
                event_id: Some(event_id),
                ..
            } if event_id == hot => Some(id.clone()),
            _ => None,
        })
        .expect("the pinned message in the conversation");
    ilse_timeline
        .edit(&item, "never open it while hot")
        .await
        .unwrap();
    wait_for(ilse_items, "the correction", |items| {
        has_text(items, "never open it while hot")
    })
    .await;
    for (who, app) in [("ilse", ilse), ("joop", joop)] {
        let mut listed = app.pins(room).await.unwrap().messages;
        // (Someone else has it once sync brings it.)
        for _ in 0..100 {
            if who == "ilse"
                || listed
                    .iter()
                    .any(|p| p.text.as_deref() == Some("never open it while hot"))
            {
                break;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
            listed = app.pins(room).await.unwrap().messages;
        }
        let said: Vec<_> = (listed.iter())
            .map(|p| (p.text.as_deref(), p.edited))
            .collect();
        assert_eq!(
            said,
            [
                (Some("sign the rota"), false),
                (Some("never open it while hot"), true)
            ],
            "at {who}"
        );
        assert_eq!(listed[1].event_id, hot, "the message itself, at {who}");
    }
}

/// A device signed in afresh has the room from the room list, without the room's pinned
/// state (that comes with opening the room, later): it is told what is pinned all the
/// same, and a pin made there keeps the one there was. (It was told "nothing", and pinned
/// over what was.) `hot` is pinned, `rota` is not.
async fn pinned_on_a_fresh_device(
    lab: &str,
    ilse: &App,
    ilse_name: &str,
    room: &str,
    hot: &str,
    rota: &str,
) {
    let fresh_dir = tempfile::tempdir().unwrap();
    let fresh_store = StoreConfig {
        base: fresh_dir.path().to_str().unwrap().to_owned(),
        key: None,
    };
    let (fresh, _fresh_sub, mut fresh_rooms) =
        syncing(&fresh_store, lab, ilse_name, "ilse-secret-1").await;
    wait_for(&mut fresh_rooms, "the room on ilse's new device", |rooms| {
        find(rooms, room).map(|_| ())
    })
    .await;
    let told: Vec<_> = (fresh.pins(room).await.unwrap().messages)
        .into_iter()
        .map(|p| p.event_id)
        .collect();
    assert_eq!(told, [hot], "what is pinned, on a device just signed in");
    fresh.set_pinned(room, rota, true).await.unwrap();
    let mut at_ilse = Vec::new();
    for _ in 0..100 {
        at_ilse = (ilse.pins(room).await.unwrap().messages)
            .into_iter()
            .map(|p| p.event_id)
            .collect();
        if at_ilse.len() == 2 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert_eq!(at_ilse, [rota, hot], "both pinned");
    let told: Vec<_> = (fresh.pins(room).await.unwrap().messages)
        .into_iter()
        .map(|p| p.event_id)
        .collect();
    assert_eq!(told, [rota, hot], "and so on the new device");
}

/// The list of pins asked for just before a pin is made, its answer held up on the way (by
/// the lab proxy, as a slow network can) until the pin has been answered and the list read
/// again, on a device whose SDK holds no pins (sync stopped): the late answer, from before
/// the pin, is neither told to the call that asked for it nor kept for the next look at the
/// list; both tell what the server keeps. (Both told the list without the new pin.)
#[tokio::test(flavor = "multi_thread")]
async fn a_late_answer_about_pins_cannot_undo_a_new_pin() {
    use serde_json::json;

    fn ids(list: smaltino_core::Pins) -> Vec<String> {
        list.messages.into_iter().map(|p| p.event_id).collect()
    }

    let Some(lab) = lab_url() else { return };
    let proxy = Proxy::start(&lab);
    let dir = tempfile::tempdir().unwrap();
    let store = StoreConfig {
        base: dir.path().to_str().unwrap().to_owned(),
        key: None,
    };
    let name = format!("latepin{}", common::run());
    register(&lab, &name, "latepin-secret-1").await;
    let (app, _sub, mut rooms) = syncing(&store, proxy.url(), &name, "latepin-secret-1").await;
    let room = app
        .create_room(Some("Shelf"), &[], false, None)
        .await
        .unwrap();
    wait_for(&mut rooms, "the shelf in the list", |rooms| {
        find(rooms, &room).map(|_| ())
    })
    .await;

    // Keep sync from bringing the pins to the SDK. Seed directly at the homeserver,
    // outside both the app's cache and the proxy that watches this device.
    app.stop_sync().await;
    let http = reqwest::Client::new();
    let access = token(&app);
    let blue = api_say_id(&http, &lab, &access, &room, "blue").await;
    let green = api_say_id(&http, &lab, &access, &room, "green").await;
    let red = api_say_id(&http, &lab, &access, &room, "red").await;
    let state = format!("{lab}/_matrix/client/v3/rooms/{room}/state/m.room.pinned_events/");
    http.put(&state)
        .bearer_auth(&access)
        .json(&json!({"pinned": [blue]}))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap();
    let room_id = matrix_sdk::ruma::RoomId::parse(&room).unwrap();
    let sdk = app.client().get_room(&room_id).unwrap();
    assert!(sdk.pinned_event_ids().is_none());

    let path = r"/state/m\.room\.pinned_events/?(?:\?.*)?$";
    let query = json!({"path": path, "token": access});
    let rule = proxy
        .add(&json!({
            "action": "hold", "method": "GET", "path": path, "token": access,
            "times": 1, "seconds": TIMEOUT.as_secs(),
        }))
        .await;
    let held = |p: &Passed| p.rule == Some(rule) && p.state == "held" && p.upstream == Some(200);
    let change = async {
        // Wait for the actual reply. Keep the token-bearing log out of timeout reports.
        while !proxy.log(&query).await.iter().any(held) {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        app.set_pinned(&room, &green, true).await.unwrap();
        let updated = ids(app.pins(&room).await.unwrap());
        let calls = proxy.log(&query).await;
        proxy.remove(rule).await;
        let methods: Vec<_> = calls.iter().map(|p| p.method.as_str()).collect();
        assert_eq!(methods, ["GET", "GET", "PUT", "GET"]);
        assert!(calls.iter().all(|p| p.upstream == Some(200)));
        assert!(
            held(&calls[0]),
            "the first reply stayed held through refresh"
        );
        updated
    };
    let (first, updated) =
        tokio::time::timeout(TIMEOUT, async { tokio::join!(app.pins(&room), change) })
            .await
            .expect("the change and refresh can finish while the first answer waits");
    let next = ids(app.pins(&room).await.unwrap());
    assert!(sdk.pinned_event_ids().is_none());

    // What the server keeps, asked of it directly.
    let at_server = || async {
        let state: serde_json::Value = (http.get(&state).bearer_auth(&access).send().await)
            .unwrap()
            .error_for_status()
            .unwrap()
            .json()
            .await
            .unwrap();
        state["pinned"].clone()
    };
    assert_eq!(
        updated,
        [green.clone(), blue.clone()],
        "read again after the pin"
    );
    assert_eq!(
        ids(first.unwrap()),
        updated,
        "the first call, answered late"
    );
    assert_eq!(next, updated, "the next look at the list");
    assert_eq!(at_server().await, json!([blue, green]), "at the server");

    // A further change keeps both pins. Asking twice sends just one more write.
    app.set_pinned(&room, &red, true).await.unwrap();
    app.set_pinned(&room, &red, true).await.unwrap();
    let writes = proxy.log(&json!({"path": path, "method": "PUT"})).await;
    assert_eq!(writes.len(), 2);
    assert_eq!(at_server().await, json!([blue, green, red]));
    assert_eq!(ids(app.pins(&room).await.unwrap()), [red, green, blue]);
}

/// Asks for what came before until `done` holds, as a view does with a timeline that the
/// SDK emptied; whether it came to hold.
async fn paginate_until(
    timeline: &smaltino_core::TimelineHandle,
    items: &watch::Receiver<Vec<TimelineItem>>,
    done: impl Fn(&[TimelineItem]) -> bool,
) -> bool {
    for _ in 0..60 {
        if done(&items.borrow()) {
            return true;
        }
        let _ = timeline.paginate_backwards(30).await;
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
    done(&items.borrow())
}

/// Someone ignored is out of the timelines: what they wrote before, once the timeline is
/// filled again (the SDK empties it when the list changes and asks the server anew, and a
/// server need not leave their messages out of that answer), and what they write after.
/// Who they are as a member stays. No longer ignored, what they wrote before is back.
#[tokio::test(flavor = "multi_thread")]
#[allow(clippy::too_many_lines)] // one story, told in order
async fn an_ignored_person_stays_out_of_the_timeline() {
    let Some(lab) = lab_url() else { return };
    let dir = tempfile::tempdir().unwrap();
    let store = StoreConfig {
        base: dir.path().to_str().unwrap().to_owned(),
        key: None,
    };
    let run = common::run();
    let (rika_name, teun_name) = (format!("rika{run}"), format!("teun{run}"));
    register(&lab, &rika_name, "rika-secret-1").await;
    let teun_id = register(&lab, &teun_name, "teun-secret-1").await;
    let (rika, _rika_sub, _rika_rooms) = syncing(&store, &lab, &rika_name, "rika-secret-1").await;
    let (teun, _teun_sub, mut teun_rooms) =
        syncing(&store, &lab, &teun_name, "teun-secret-1").await;
    let room = rika
        .create_room(Some("Glaze shelf"), &[teun_id.to_string()], true, None)
        .await
        .unwrap();
    wait_for(&mut teun_rooms, "teun's invitation", |rooms| {
        find(rooms, &room).map(|_| ())
    })
    .await;
    teun.join_room(&room).await.unwrap();
    let (on_rika, mut rika_items) = channel::<Vec<TimelineItem>>();
    let rika_timeline = rika.open_timeline(&room, on_rika).await.unwrap();
    let (on_teun, _teun_items) = channel::<Vec<TimelineItem>>();
    let teun_timeline = teun.open_timeline(&room, on_teun).await.unwrap();
    wait_until_known(&teun, &rika).await;
    wait_until_known(&rika, &teun).await;
    teun_timeline
        .send_text("the celadon is mine")
        .await
        .unwrap();
    rika_timeline
        .send_text("the shelf is shared")
        .await
        .unwrap();
    let celadon = wait_for(&mut rika_items, "both messages at rika", |items| {
        has_text(items, "the shelf is shared")?;
        Some(message_and_thread(items, "the celadon is mine")?.0)
    })
    .await;
    rika.set_pinned(&room, &celadon, true).await.unwrap();
    let (on_change, mut updates) = collecting::<u32>();
    let _visibility = rika.subscribe_pin_visibility(on_change);
    let initial = wait_for(&mut updates, "initial pin visibility", |v| {
        v.first().copied()
    })
    .await;
    let before = rika.pins(&room).await.unwrap().messages;
    assert_eq!(before[0].text.as_deref(), Some("the celadon is mine"));

    // Ignored: told so at once, and their message gone, also once the timeline is filled
    // again. The SDK empties it first, and a view fills it by asking for what came before,
    // as this does: rika's own message back means it was.
    rika.set_ignored(teun_id.as_str(), true).await.unwrap();
    let hidden = wait_for(&mut updates, "pins after ignoring", |v| {
        v.last().copied().filter(|n| *n != initial)
    })
    .await;
    let pinned = rika.pins(&room).await.unwrap();
    assert!(pinned.may_change);
    assert_eq!(pinned.messages.len(), 1);
    let pin = &pinned.messages[0];
    assert_eq!(pin.event_id, celadon);
    assert!(pin.text.is_none() && pin.sender.is_none() && pin.timestamp.is_none() && !pin.edited);
    assert!(
        rika.standing(&room, teun_id.as_str())
            .await
            .unwrap()
            .ignored
    );
    let refilled = |items: &[TimelineItem]| {
        has_text(items, "the shelf is shared").is_some()
            && has_text(items, "the celadon is mine").is_none()
    };
    let done = paginate_until(&rika_timeline, &rika_items, refilled).await;
    let texts = |items: &[TimelineItem]| {
        items
            .iter()
            .filter_map(text_of)
            .map(str::to_owned)
            .collect::<Vec<_>>()
    };
    assert!(
        done,
        "rika's message without teun's: {:?}",
        texts(&rika_items.borrow())
    );
    // What they write now does not come either.
    teun_timeline.send_text("the tenmoku too").await.unwrap();
    rika_timeline.send_text("the kiln at nine").await.unwrap();
    wait_for(&mut rika_items, "rika's next message", |items| {
        has_text(items, "the kiln at nine")
    })
    .await;
    tokio::time::sleep(Duration::from_secs(2)).await;
    let items = rika_items.borrow().clone();
    assert_eq!(has_text(&items, "the celadon is mine"), None);
    assert_eq!(has_text(&items, "the tenmoku too"), None);

    // No longer ignored: what they wrote before is there again.
    rika.set_ignored(teun_id.as_str(), false).await.unwrap();
    wait_for(&mut updates, "pins after unignoring", |v| {
        v.last().copied().filter(|n| *n != hidden)
    })
    .await;
    assert!(
        !rika
            .standing(&room, teun_id.as_str())
            .await
            .unwrap()
            .ignored
    );
    let back = paginate_until(&rika_timeline, &rika_items, |items| {
        has_text(items, "the celadon is mine").is_some()
    })
    .await;
    assert!(
        back,
        "teun's first message back: {:?}",
        texts(&rika_items.borrow())
    );
    assert_eq!(rika.pins(&room).await.unwrap().messages, before);
    rika.set_pinned(&room, &celadon, false).await.unwrap();
    assert_eq!(rika.pins(&room).await.unwrap().messages, []);
}

/// The people the user ignores, listed as the settings show them: by name where their
/// server gives one, by Matrix ID where it does not (someone it does not know at all), in
/// the order of their names; and each one let go again from the list.
#[tokio::test(flavor = "multi_thread")]
async fn the_ignored_people_are_listed_and_let_go() {
    let Some(lab) = lab_url() else { return };
    let dir = tempfile::tempdir().unwrap();
    let store = StoreConfig {
        base: dir.path().to_str().unwrap().to_owned(),
        key: None,
    };
    let run = common::run();
    let (tamar_name, elko_name) = (format!("tamar{run}"), format!("elko{run}"));
    register(&lab, &tamar_name, "tamar-secret-1").await;
    let elko_id = register(&lab, &elko_name, "elko-secret-1").await;
    let (tamar, _tamar_sub, _tamar_rooms) =
        syncing(&store, &lab, &tamar_name, "tamar-secret-1").await;
    let (elko, _elko_sub, _elko_rooms) = syncing(&store, &lab, &elko_name, "elko-secret-1").await;
    elko.set_display_name("Elko Zwart").await.unwrap();
    // Someone nobody registered: their server has no profile for them.
    let nemo_id = format!("@nemo{run}:{}", elko_id.server_name());

    assert_eq!(tamar.ignored_people().await.unwrap(), vec![]);
    tamar.set_ignored(elko_id.as_str(), true).await.unwrap();
    tamar.set_ignored(&nemo_id, true).await.unwrap();
    let listed = tamar.ignored_people().await.unwrap();
    assert_eq!(
        listed,
        vec![
            Person {
                user_id: elko_id.to_string(),
                display_name: Some("Elko Zwart".to_owned()),
                avatar_url: None,
            },
            Person {
                user_id: nemo_id.clone(),
                display_name: None,
                avatar_url: None,
            },
        ]
    );

    // Let go one by one: the list follows at once.
    tamar.set_ignored(elko_id.as_str(), false).await.unwrap();
    let listed = tamar.ignored_people().await.unwrap();
    assert_eq!(
        listed
            .iter()
            .map(|p| p.user_id.as_str())
            .collect::<Vec<_>>(),
        [nemo_id.as_str()]
    );
    tamar.set_ignored(&nemo_id, false).await.unwrap();
    assert_eq!(tamar.ignored_people().await.unwrap(), vec![]);
}

/// A device that has just signed in does not hold the list of who is ignored until the first
/// sync has brought it. It said "You are not ignoring anyone" meanwhile, to stop ignoring
/// someone did nothing, and to ignore someone wrote a list of that one person over the
/// account's.
#[tokio::test(flavor = "multi_thread")]
async fn who_is_ignored_is_known_and_kept_before_the_first_sync() {
    let Some(lab) = lab_url() else { return };
    let dir = tempfile::tempdir().unwrap();
    let store = StoreConfig {
        base: dir.path().to_str().unwrap().to_owned(),
        key: None,
    };
    let name = format!("onno{}", common::run());
    let onno = register(&lab, &name, "onno-secret-1").await;
    let access = common::api_login(&lab, &name, "onno-secret-1").await;
    // (Nobody registered: their Matrix IDs are all there is to know of them.)
    let [ada, bram, cato] = ["ada", "bram", "cato"]
        .map(|who| format!("@{who}{}:{}", common::run(), onno.server_name()));
    let list = format!("{lab}/_matrix/client/v3/user/{onno}/account_data/m.ignored_user_list");
    let http = reqwest::Client::new();
    http.put(&list)
        .bearer_auth(&access)
        .json(&serde_json::json!({ "ignored_users": { ada.as_str(): {}, bram.as_str(): {} } }))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap();
    let on_the_server = async || {
        let answer = http.get(&list).bearer_auth(&access).send().await.unwrap();
        let content: serde_json::Value = answer.json().await.unwrap();
        let mut ignored: Vec<String> = content["ignored_users"]
            .as_object()
            .unwrap()
            .keys()
            .cloned()
            .collect();
        ignored.sort();
        ignored
    };

    // Signed in and not syncing yet.
    let app = common::sign_in(&store, &lab, &name, "onno-secret-1").await;
    let listed = app.ignored_people().await.unwrap();
    let ids: Vec<_> = listed
        .iter()
        .map(|person| person.user_id.as_str())
        .collect();
    assert_eq!(ids, [ada.as_str(), bram.as_str()], "who is ignored");

    app.set_ignored(&cato, true).await.unwrap();
    assert_eq!(
        on_the_server().await,
        [ada.as_str(), bram.as_str(), cato.as_str()],
        "one more"
    );
    app.set_ignored(&ada, false).await.unwrap();
    assert_eq!(
        on_the_server().await,
        [bram.as_str(), cato.as_str()],
        "one let go"
    );
}

/// When the list of who is ignored changes, the SDK empties its cache of every room and
/// fills it again: a message that comes in before a room is filled again is the latest,
/// with all that came before it still to be fetched, not the whole conversation. For that
/// the SDK needs the sync answer to say where to page back from (`prev_batch`), which
/// asaroton's sliding sync left out of an answer that is not limited (2 December 2026):
/// the new message was all there was, as in `an_ignored_person_stays_out_of_the_timeline`
/// in the soak, once a late sync answer brought Rika's own message back after the cache
/// was emptied.
#[tokio::test(flavor = "multi_thread")]
async fn a_message_after_the_ignore_list_changed_keeps_what_came_before() {
    let Some(lab) = lab_url() else { return };
    let dir = tempfile::tempdir().unwrap();
    let store = StoreConfig {
        base: dir.path().to_str().unwrap().to_owned(),
        key: None,
    };
    let run = common::run();
    let (rika_name, teun_name, mats_name) = (
        format!("sien{run}"),
        format!("lotje{run}"),
        format!("mats{run}"),
    );
    register(&lab, &rika_name, "rika-secret-1").await;
    let teun_id = register(&lab, &teun_name, "teun-secret-1").await;
    let mats_id = register(&lab, &mats_name, "mats-secret-1").await;
    let (rika, _rika_sub, _rika_rooms) = syncing(&store, &lab, &rika_name, "rika-secret-1").await;
    let (teun, _teun_sub, mut teun_rooms) =
        syncing(&store, &lab, &teun_name, "teun-secret-1").await;
    let room = rika
        .create_room(Some("Glaze shelf"), &[teun_id.to_string()], true, None)
        .await
        .unwrap();
    wait_for(&mut teun_rooms, "teun's invitation", |rooms| {
        find(rooms, &room).map(|_| ())
    })
    .await;
    teun.join_room(&room).await.unwrap();
    let (on_rika, mut rika_items) = channel::<Vec<TimelineItem>>();
    let rika_timeline = rika.open_timeline(&room, on_rika).await.unwrap();
    let (on_teun, _teun_items) = channel::<Vec<TimelineItem>>();
    let teun_timeline = teun.open_timeline(&room, on_teun).await.unwrap();
    wait_until_known(&teun, &rika).await;
    wait_until_known(&rika, &teun).await;
    // One after the other on the server too: sending only puts a message in line.
    teun_timeline
        .send_text("the celadon is mine")
        .await
        .unwrap();
    wait_for(&mut rika_items, "teun's message at rika", |items| {
        has_text(items, "the celadon is mine")
    })
    .await;
    rika_timeline
        .send_text("the shelf is shared")
        .await
        .unwrap();
    wait_for(&mut rika_items, "rika's message on the server", |items| {
        is_sent(items, "the shelf is shared")
    })
    .await;

    // Rika ignores someone who is not in the room: her conversation is emptied, to be
    // filled again. Teun writes before it is. (The SDK empties its cache a moment after it
    // holds the new list, which is when `set_ignored` is done. Waiting for the timeline
    // to be seen empty does not do on Synapse, which sends the room again at once.)
    rika.set_ignored(mats_id.as_str(), true).await.unwrap();
    tokio::time::sleep(Duration::from_secs(1)).await;
    teun_timeline.send_text("the raku too").await.unwrap();
    wait_for(&mut rika_items, "teun's new message at rika", |items| {
        has_text(items, "the raku too")
    })
    .await;
    let whole = |items: &[TimelineItem]| {
        has_text(items, "the celadon is mine").is_some()
            && has_text(items, "the shelf is shared").is_some()
            && has_text(items, "the raku too").is_some()
    };
    let back = paginate_until(&rika_timeline, &rika_items, whole).await;
    let texts: Vec<String> = (rika_items.borrow().iter())
        .filter_map(text_of)
        .map(str::to_owned)
        .collect();
    assert!(back, "what came before the new message: {texts:?}");
    assert_eq!(
        texts,
        ["the celadon is mine", "the shelf is shared", "the raku too"],
        "in order, once each"
    );
}

/// A pack of one's own is kept with the account: filled from any room, there in every
/// room, and what is in it is sent as a sticker like any other.
#[tokio::test(flavor = "multi_thread")]
async fn ones_own_pack_of_stickers_goes_everywhere() {
    let Some(lab) = lab_url() else { return };
    let dir = tempfile::tempdir().unwrap();
    let store = StoreConfig {
        base: dir.path().to_str().unwrap().to_owned(),
        key: None,
    };
    let run = common::run();
    let (kees_name, lot_name) = (format!("kees{run}"), format!("lot{run}"));
    register(&lab, &kees_name, "kees-secret-1").await;
    let lot_id = register(&lab, &lot_name, "lot-secret-1").await;
    let (kees, _kees_sub, _kees_rooms) = syncing(&store, &lab, &kees_name, "kees-secret-1").await;
    let (lot, _lot_sub, mut lot_rooms) = syncing(&store, &lab, &lot_name, "lot-secret-1").await;
    // A room that is not Lot's to change: her own pack is on offer there all the same.
    let room = kees
        .create_room(Some("Sticker swap"), &[lot_id.to_string()], false, None)
        .await
        .unwrap();
    wait_for(&mut lot_rooms, "lot's invitation", |rooms| {
        find(rooms, &room).map(|_| ())
    })
    .await;
    lot.join_room(&room).await.unwrap();
    let own = lot.image_packs(&room).await.unwrap().remove(0);
    assert!(own.room_id.is_none() && own.may_change && own.everywhere);
    assert_eq!((own.name.as_str(), own.images.len()), ("My stickers", 0));

    let url = lot
        .upload_for_pack("image/png", PICTURE.to_vec())
        .await
        .unwrap();
    assert!(url.starts_with("mxc://"));
    let wave = smaltino_core::PackImage {
        name: "wave".to_owned(),
        url,
        body: "A hand waving".to_owned(),
        mime: Some("image/png".to_owned()),
        width: Some(2),
        height: Some(2),
        size: Some(PICTURE.len() as u64),
    };
    lot.put_in_own_pack(vec![wave.clone()], Some("Drawn by Lot"), PackUse::Both)
        .await
        .unwrap();
    // It is there at once, as it was put, with whom it is owed to.
    let own = lot.image_packs(&room).await.unwrap().remove(0);
    assert_eq!(own.images, std::slice::from_ref(&wave));
    assert_eq!(own.attribution.as_deref(), Some("Drawn by Lot"));

    let (on_kees, mut kees_items) = channel::<Vec<TimelineItem>>();
    let _kees_timeline = kees.open_timeline(&room, on_kees).await.unwrap();
    let (on_lot, _lot_items) = channel::<Vec<TimelineItem>>();
    let lot_timeline = lot.open_timeline(&room, on_lot).await.unwrap();
    lot_timeline.send_sticker(wave).await.unwrap();
    wait_for(&mut kees_items, "the sticker at kees", |items| {
        items.iter().find_map(|item| match item {
            TimelineItem::Event {
                body: EventBody::Media { filename, .. },
                ..
            } if filename == "A hand waving" => Some(()),
            _ => None,
        })
    })
    .await;

    lot.remove_from_own_pack("wave").await.unwrap();
    assert_eq!(lot.image_packs(&room).await.unwrap()[0].images, []);
    assert!(lot.remove_from_own_pack("wave").await.is_err());
}

/// A room is run by those its rules let: who may come in, who may read what went before,
/// its address, encryption, what it takes to do each thing, and who has which role.
#[tokio::test(flavor = "multi_thread")]
#[allow(clippy::too_many_lines)]
async fn a_room_is_run_by_its_settings() {
    let Some(lab) = lab_url() else { return };
    let dir = tempfile::tempdir().unwrap();
    let store = StoreConfig {
        base: dir.path().to_str().unwrap().to_owned(),
        key: None,
    };
    let run = common::run();
    let (mies_name, noor_name) = (format!("mies{run}"), format!("noor{run}"));
    let mies_id = register(&lab, &mies_name, "mies-secret-1").await;
    let noor_id = register(&lab, &noor_name, "noor-secret-1").await;
    let (mies, _mies_sub, _mies_rooms) = syncing(&store, &lab, &mies_name, "mies-secret-1").await;
    let (noor, _noor_sub, mut noor_rooms) =
        syncing(&store, &lab, &noor_name, "noor-secret-1").await;
    let room = mies
        .create_room(Some("Wheel room"), &[noor_id.to_string()], false, None)
        .await
        .unwrap();
    wait_for(&mut noor_rooms, "noor's invitation", |rooms| {
        find(rooms, &room).map(|_| ())
    })
    .await;
    noor.join_room(&room).await.unwrap();
    // The room's state is with both, in full.
    let (on_mies, _mies_items) = channel::<Vec<TimelineItem>>();
    let _mies_timeline = mies.open_timeline(&room, on_mies).await.unwrap();
    let (on_noor, _noor_items) = channel::<Vec<TimelineItem>>();
    let _noor_timeline = noor.open_timeline(&room, on_noor).await.unwrap();

    // As it was made: by invitation, its history for members, no address, not encrypted;
    // all of it Mies's to change, none of it Noor's.
    let made = mies.room_settings(&room).await.unwrap();
    assert_eq!(
        (
            made.joining,
            made.history,
            made.address.as_deref(),
            made.encrypted
        ),
        (Joining::Invited, History::Everything, None, false)
    );
    assert!(
        made.may_set_joining
            && made.may_set_history
            && made.may_set_address
            && made.may_encrypt
            && made.may_set_levels
    );
    let guest = noor.room_settings(&room).await.unwrap();
    assert!(!guest.may_set_joining && !guest.may_set_levels && !guest.may_encrypt);
    assert!(noor.set_joining(&room, Joining::Anyone).await.is_err());

    mies.set_joining(&room, Joining::Anyone).await.unwrap();
    mies.set_history(&room, History::SinceJoined).await.unwrap();
    let address = format!("#wheel-room-{run}:{}", mies_id.server_name());
    mies.set_address(&room, Some(&address)).await.unwrap();
    // The lab's Synapse lets nobody list a room; where it can be listed, it then is.
    let listed = mies.set_listed(&room, true).await.is_ok();
    let now = mies.room_settings(&room).await.unwrap();
    assert_eq!(now.listed, listed);
    assert_eq!(
        (now.joining, now.history, now.address.as_deref()),
        (
            Joining::Anyone,
            History::SinceJoined,
            Some(address.as_str())
        )
    );
    assert!(matches!(
        mies.set_address(&room, Some("wheel room")).await,
        Err(smaltino_core::Error::NotARoomAddress(_))
    ));
    assert!(mies.set_joining(&room, Joining::Other).await.is_err());

    // What it takes to invite is raised, and Noor is raised with it.
    let mut levels = now.levels;
    assert_eq!((levels.say, levels.invite), (Role::Member, Role::Member));
    levels.invite = Role::Moderator;
    levels.delete = Role::Admin;
    mies.set_levels(&room, now.levels, levels).await.unwrap();
    assert_eq!(mies.room_settings(&room).await.unwrap().levels, levels);
    mies.set_role(&room, noor_id.as_str(), Role::Moderator)
        .await
        .unwrap();
    assert!(
        mies.set_role(&room, noor_id.as_str(), Role::Creator)
            .await
            .is_err()
    );
    // A moderator may change who comes in, which Noor could not before.
    let mut raised = false;
    for _ in 0..100 {
        raised = noor.room_settings(&room).await.unwrap().may_set_joining;
        if raised {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert!(raised, "noor was not made a moderator");
    assert!(!noor.room_settings(&room).await.unwrap().may_set_levels);

    // The address is taken away again; encryption is switched on, and stays on.
    mies.set_address(&room, None).await.unwrap();
    mies.encrypt_room(&room).await.unwrap();
    let last = mies.room_settings(&room).await.unwrap();
    assert_eq!(last.address, None);
    assert!(last.encrypted && !last.may_encrypt);
}

/// Changes a room's power levels over the plain API, as another client would: `change`
/// is given them as the room has them now.
async fn put_power_levels(
    lab: &str,
    app: &App,
    room: &str,
    change: impl FnOnce(&mut serde_json::Value),
) {
    let url = format!("{lab}/_matrix/client/v3/rooms/{room}/state/m.room.power_levels/");
    let mut levels = power_levels_at_server(lab, app, room).await;
    change(&mut levels);
    reqwest::Client::new()
        .put(&url)
        .bearer_auth(token(app))
        .json(&levels)
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap();
}

/// The power levels of a room as the homeserver keeps them.
async fn power_levels_at_server(lab: &str, app: &App, room: &str) -> serde_json::Value {
    reqwest::Client::new()
        .get(format!(
            "{lab}/_matrix/client/v3/rooms/{room}/state/m.room.power_levels/"
        ))
        .bearer_auth(token(app))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap()
}

/// Whether the user may call in a room is said before she does (`RoomSummary::may_call`), as
/// the room's power levels have it: a member may in a room made here, and may not where
/// another client's room says nothing of calls (state takes 50 there). Told as it changes: a
/// room that keeps calls to its moderators, and the member made one of them.
#[tokio::test(flavor = "multi_thread")]
async fn a_member_is_told_before_calling_whether_she_may() {
    let Some(lab) = lab_url() else { return };
    let dir = tempfile::tempdir().unwrap();
    let store = StoreConfig {
        base: dir.path().to_str().unwrap().to_owned(),
        key: None,
    };
    let run = common::run();
    let (beller_name, luister_name) = (format!("beller{run}"), format!("luister{run}"));
    register(&lab, &beller_name, "beller-secret-1").await;
    let luister_id = register(&lab, &luister_name, "luister-secret-1").await;
    let (beller, _beller_sub, mut beller_rooms) =
        syncing(&store, &lab, &beller_name, "beller-secret-1").await;
    let (luister, _luister_sub, mut luister_rooms) =
        syncing(&store, &lab, &luister_name, "luister-secret-1").await;
    let room = beller
        .create_room(Some("Bells"), &[luister_id.to_string()], true, None)
        .await
        .unwrap();
    let invited = wait_for(&mut luister_rooms, "luister's invitation", |rooms| {
        find(rooms, &room).cloned()
    })
    .await;
    assert!(!invited.may_call, "not in it yet");
    luister.join_room(&room).await.unwrap();
    wait_for(
        &mut luister_rooms,
        "a room made here: all may call",
        |rooms| find(rooms, &room).filter(|r| r.may_call).map(|_| ()),
    )
    .await;

    // Another client's room, which says nothing of calls.
    put_power_levels(&lab, &beller, &room, |levels| {
        levels["events"]
            .as_object_mut()
            .unwrap()
            .remove("org.matrix.msc3401.call.member");
    })
    .await;
    wait_for(&mut luister_rooms, "kept to the moderators", |rooms| {
        find(rooms, &room).filter(|r| !r.may_call).map(|_| ())
    })
    .await;
    wait_for(&mut beller_rooms, "who made it still may", |rooms| {
        find(rooms, &room).filter(|r| r.may_call).map(|_| ())
    })
    .await;

    beller
        .set_role(&room, luister_id.as_str(), Role::Moderator)
        .await
        .unwrap();
    wait_for(&mut luister_rooms, "made a moderator, she may", |rooms| {
        find(rooms, &room).filter(|r| r.may_call).map(|_| ())
    })
    .await;
}

/// Whether the user may write in a room is said before she writes (`App::subscribe_posting`),
/// by the level it takes for the kind of event a message goes out as there: a member at 0
/// is told she may not where every message takes 50 (`events_default`), where a plain
/// message does by name in a room that is not encrypted (`events["m.room.message"]`), and
/// where an encrypted one does by name in a room that is (`events["m.room.encrypted"]`).
/// Reactions take 50 only where everything does. Made a moderator, she is told she may, as
/// it happens.
#[tokio::test(flavor = "multi_thread")]
async fn a_member_is_told_before_writing_whether_she_may() {
    use smaltino_core::Posting;
    let Some(lab) = lab_url() else { return };
    let dir = tempfile::tempdir().unwrap();
    let store = StoreConfig {
        base: dir.path().to_str().unwrap().to_owned(),
        key: None,
    };
    let run = common::run();
    let (herald_name, lezer_name) = (format!("herald{run}"), format!("lezer{run}"));
    register(&lab, &herald_name, "herald-secret-1").await;
    let lezer_id = register(&lab, &lezer_name, "lezer-secret-1").await;
    let (herald, _herald_sub, _herald_rooms) =
        syncing(&store, &lab, &herald_name, "herald-secret-1").await;
    let (lezer, _lezer_sub, mut lezer_rooms) =
        syncing(&store, &lab, &lezer_name, "lezer-secret-1").await;
    // Each room: its name, whether it is encrypted, what it takes 50 to send, and whether
    // reactions take 50 with it.
    let rooms = [
        ("Announcements", false, "events_default", true),
        ("Plain notices", false, "m.room.message", false),
        ("Sealed notices", true, "m.room.encrypted", false),
    ];
    for (name, encrypted, rule, reactions_too) in rooms {
        let room = herald
            .create_room(Some(name), &[lezer_id.to_string()], encrypted, None)
            .await
            .unwrap();
        wait_for(&mut lezer_rooms, "lezer's invitation", |rooms| {
            find(rooms, &room).map(|_| ())
        })
        .await;
        lezer.join_room(&room).await.unwrap();
        // Open, as the app has it open to write in.
        let (on_items, _items) = channel::<Vec<TimelineItem>>();
        let _timeline = lezer.open_timeline(&room, on_items).await.unwrap();
        let (on_posting, mut posting) = collecting::<Posting>();
        let _posting = lezer.subscribe_posting(&room, on_posting).unwrap();
        wait_for(&mut posting, &format!("{name}: she may write"), |seen| {
            seen.last().filter(|now| now.may_post).map(|_| ())
        })
        .await;

        put_power_levels(&lab, &herald, &room, |levels| {
            if rule == "events_default" {
                levels["events_default"] = 50.into();
            } else {
                levels["events"][rule] = 50.into();
            }
        })
        .await;
        let muted = wait_for(
            &mut posting,
            &format!("{name}: she may not write"),
            |seen| seen.last().filter(|now| !now.may_post).copied(),
        )
        .await;
        assert_eq!(muted.may_react, !reactions_too, "{name}");
        assert_eq!(lezer.posting(&room).await.unwrap(), muted, "{name}");

        herald
            .set_role(&room, lezer_id.as_str(), Role::Moderator)
            .await
            .unwrap();
        wait_for(
            &mut posting,
            &format!("{name}: she may write once raised"),
            |seen| {
                seen.last()
                    .filter(|now| now.may_post && now.may_react)
                    .map(|_| ())
            },
        )
        .await;
    }
}

/// Who may write, in a room's settings (`Levels::say`), is read where the room keeps it,
/// and set there: in the level the room names for the kind of event a message goes out as
/// (`events["m.room.message"]`; `events["m.room.encrypted"]` in an encrypted room, with a
/// level named for plain messages kept in step), where it names one. What every other
/// message takes (`events_default`) is left as it was.
#[tokio::test(flavor = "multi_thread")]
async fn who_may_write_is_set_where_the_room_keeps_it() {
    let Some(lab) = lab_url() else { return };
    let dir = tempfile::tempdir().unwrap();
    let store = StoreConfig {
        base: dir.path().to_str().unwrap().to_owned(),
        key: None,
    };
    let run = common::run();
    let name = format!("redacteur{run}");
    register(&lab, &name, "redacteur-secret-1").await;
    let (app, _sub, _rooms) = syncing(&store, &lab, &name, "redacteur-secret-1").await;
    for (encrypted, named) in [
        (false, vec!["m.room.message"]),
        (true, vec!["m.room.encrypted", "m.room.message"]),
    ] {
        let room = app
            .create_room(Some("Notices"), &[], encrypted, None)
            .await
            .unwrap();
        let (on_items, _items) = channel::<Vec<TimelineItem>>();
        let _timeline = app.open_timeline(&room, on_items).await.unwrap();
        put_power_levels(&lab, &app, &room, |levels| {
            for kind in &named {
                levels["events"][kind] = 50.into();
            }
        })
        .await;
        // Once this device has them, the settings say it takes a moderator to write.
        let mut read = None;
        for _ in 0..100 {
            let now = app.room_settings(&room).await.unwrap().levels;
            if now.say == Role::Moderator {
                read = Some(now);
                break;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        let before =
            read.unwrap_or_else(|| panic!("encrypted {encrypted}: writing does not take 50"));
        let mut levels = before;

        levels.say = Role::Admin;
        app.set_levels(&room, before, levels).await.unwrap();
        let kept = power_levels_at_server(&lab, &app, &room).await;
        for kind in &named {
            assert_eq!(kept["events"][kind], 100, "encrypted {encrypted}: {kept}");
        }
        assert_eq!(
            kept["events_default"].as_i64().unwrap_or(0),
            0,
            "encrypted {encrypted}: {kept}"
        );
        assert_eq!(app.room_settings(&room).await.unwrap().levels, levels);
    }
}

/// A power-levels event that does not say what state takes asks 50 for it, as the
/// specification has it. The settings say moderators change them; an ordinary member is
/// offered none of them, and the homeserver refuses her; a moderator is offered them all,
/// and they are hers to change. The ordinary member may not write call.member state there
/// either: her call is in the stable format, or, where the homeserver keeps no sticky
/// events, refused before anything is sent.
#[tokio::test(flavor = "multi_thread")]
#[allow(clippy::too_many_lines)] // one story, told in order
async fn state_takes_fifty_where_the_power_levels_do_not_say() {
    use matrix_sdk::ruma::{RoomId, events::room::power_levels::UserPowerLevel, int};
    use smaltino_core::{CallStatus, CallUpdate};
    let Some(lab) = lab_url() else { return };
    let dir = tempfile::tempdir().unwrap();
    let store = StoreConfig {
        base: dir.path().to_str().unwrap().to_owned(),
        key: None,
    };
    let run = common::run();
    let (tjitske_name, hessel_name, wieke_name) = (
        format!("tjitske{run}"),
        format!("hessel{run}"),
        format!("wieke{run}"),
    );
    register(&lab, &tjitske_name, "tjitske-secret-1").await;
    let hessel_id = register(&lab, &hessel_name, "hessel-secret-1").await;
    let wieke_id = register(&lab, &wieke_name, "wieke-secret-1").await;
    let (tjitske, _tjitske_sub, _tjitske_rooms) =
        syncing(&store, &lab, &tjitske_name, "tjitske-secret-1").await;
    let (hessel, _hessel_sub, mut hessel_rooms) =
        syncing(&store, &lab, &hessel_name, "hessel-secret-1").await;
    let (wieke, _wieke_sub, mut wieke_rooms) =
        syncing(&store, &lab, &wieke_name, "wieke-secret-1").await;
    let room = tjitske
        .create_room(
            Some("Kiln room"),
            &[hessel_id.to_string(), wieke_id.to_string()],
            false,
            None,
        )
        .await
        .unwrap();
    for (app, rooms) in [(&hessel, &mut hessel_rooms), (&wieke, &mut wieke_rooms)] {
        wait_for(rooms, "the invitation", |rooms| {
            find(rooms, &room).map(|_| ())
        })
        .await;
        app.join_room(&room).await.unwrap();
    }
    // The room's state is with all three, in full.
    let mut timelines = Vec::new();
    for app in [&tjitske, &hessel, &wieke] {
        let (on_items, items) = channel::<Vec<TimelineItem>>();
        timelines.push((app.open_timeline(&room, on_items).await.unwrap(), items));
    }

    // Tjitske puts power levels that name only who has which level, Wieke at 50: no
    // `state_default`, and no level for any kind of event.
    let state = format!("{lab}/_matrix/client/v3/rooms/{room}/state");
    let levels_url = format!("{state}/m.room.power_levels/");
    let http = reqwest::Client::new();
    let access = token(&tjitske);
    let get_levels = || async {
        http.get(&levels_url)
            .bearer_auth(&access)
            .send()
            .await
            .unwrap()
            .error_for_status()
            .unwrap()
            .json::<serde_json::Value>()
            .await
            .unwrap()
    };
    let mut users = get_levels().await["users"].clone();
    users[wieke_id.as_str()] = 50.into();
    http.put(&levels_url)
        .bearer_auth(&access)
        .json(&serde_json::json!({ "users": users }))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap();
    // The homeserver keeps them as they were put, without a `state_default` of its own.
    let kept = get_levels().await;
    assert!(
        kept.get("state_default").is_none() && kept.get("events").is_none(),
        "{kept}"
    );
    // (Calls may be held in the room: its call slot is open.)
    http.put(format!("{state}/m.rtc.slot/m.call%23room"))
        .bearer_auth(&access)
        .json(&serde_json::json!({"status": "open", "application": {"type": "m.call"}}))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap();
    let room_id = RoomId::parse(&room).unwrap();
    for app in [&tjitske, &hessel, &wieke] {
        let sdk_room = app.client().get_room(&room_id).unwrap();
        let mut known = false;
        for _ in 0..100 {
            known = matches!(
                sdk_room.power_levels_or_default().await.for_user(&wieke_id),
                UserPowerLevel::Int(level) if level == int!(50)
            );
            if known {
                break;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        assert!(
            known,
            "{} does not have the new power levels",
            app.user_id()
        );
    }

    // Everyone's settings say that it takes a moderator to change them, and the room's
    // name, topic and picture.
    let (made, ordinary, moderator) = (
        tjitske.room_settings(&room).await.unwrap(),
        hessel.room_settings(&room).await.unwrap(),
        wieke.room_settings(&room).await.unwrap(),
    );
    for settings in [&made, &ordinary, &moderator] {
        assert_eq!(
            (settings.levels.settings, settings.levels.describe),
            (Role::Moderator, Role::Moderator)
        );
    }
    // Hessel, at 0, is offered none of it; Wieke, at 50, and Tjitske all of it.
    let offered = |s: &smaltino_core::RoomSettings| {
        [
            s.may_set_joining,
            s.may_set_history,
            s.may_set_address,
            s.may_encrypt,
            s.may_set_levels,
            s.may_upgrade,
        ]
    };
    assert_eq!(offered(&ordinary), [false; 6]);
    assert_eq!(offered(&moderator), [true; 6]);
    assert_eq!(offered(&made), [true; 6]);
    // The homeserver has it the same way. (What the history takes was 100 before.)
    assert!(
        hessel
            .set_history(&room, History::SinceJoined)
            .await
            .is_err()
    );
    wieke
        .set_history(&room, History::SinceInvited)
        .await
        .unwrap();
    assert_eq!(
        wieke.room_settings(&room).await.unwrap().history,
        History::SinceInvited
    );

    // Hessel's call: not in call.member state, which is not his to write.
    let sdk_room = hessel.client().get_room(&room_id).unwrap();
    let sticky = common::has_sticky_events(&lab).await;
    let (on_call, mut updates) = collecting::<CallUpdate>();
    let joined = hessel.join_call(&room, on_call).await;
    let in_state = || async {
        vermiculatum_matrix_sdk::member_events(&sdk_room)
            .await
            .unwrap()
            .iter()
            .any(|e| e.sender == hessel.user_id() && e.content["application"] == "m.call")
    };
    if !sticky {
        assert!(matches!(joined, Err(Error::Call(_))), "{:?}", joined.err());
        assert!(!in_state().await);
        return;
    }
    let call = joined.unwrap();
    wait_for(&mut updates, "hessel joined or was refused", |list| {
        list.iter().find_map(|update| match update {
            CallUpdate::Status {
                status: CallStatus::Joined,
            } => Some(Ok(())),
            CallUpdate::Ended { problem } => Some(Err(problem.clone())),
            _ => None,
        })
    })
    .await
    .expect("an ordinary member can start this call");
    // (His membership comes back with sync, a moment after he is in.)
    let mut stable = false;
    for _ in 0..100 {
        stable = sdk_room.sticky_events().live().iter().any(|e| {
            e.key.sender.as_str() == hessel.user_id()
                && e.key.event_type.to_string() == vermiculatum::sticky::STABLE_EVENT_TYPE
        });
        if stable {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert_eq!((in_state().await, stable), (false, true));
    call.leave();
}

/// A stand-in for a push gateway: takes what a homeserver posts and keeps it.
async fn listening_gateway() -> (
    String,
    tokio::sync::mpsc::UnboundedReceiver<serde_json::Value>,
) {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    // Not 127.0.0.1: a homeserver rightly refuses to call its own machine for a user,
    // and the lab's is told of this one address that it may (scripts/lab.sh).
    let listener = tokio::net::TcpListener::bind("127.0.0.2:0").await.unwrap();
    let address = format!(
        "http://{}/_matrix/push/v1/notify",
        listener.local_addr().unwrap()
    );
    let (send, posted) = tokio::sync::mpsc::unbounded_channel();
    tokio::spawn(async move {
        loop {
            let Ok((mut stream, _)) = listener.accept().await else {
                return;
            };
            let send = send.clone();
            tokio::spawn(async move {
                // One request: its head, then as much body as the head says there is.
                let mut read = Vec::new();
                let mut buffer = [0; 4096];
                let body = loop {
                    let Ok(n) = stream.read(&mut buffer).await else {
                        return;
                    };
                    if n == 0 {
                        return;
                    }
                    read.extend_from_slice(&buffer[..n]);
                    let Some(end) = read.windows(4).position(|w| w == b"\r\n\r\n") else {
                        continue;
                    };
                    let head = String::from_utf8_lossy(&read[..end]).to_lowercase();
                    let length = head
                        .lines()
                        .find_map(|line| line.strip_prefix("content-length:"))
                        .and_then(|value| value.trim().parse::<usize>().ok())
                        .unwrap_or(0);
                    if read.len() >= end + 4 + length {
                        break read[end + 4..end + 4 + length].to_vec();
                    }
                };
                if let Ok(posted) = serde_json::from_slice(&body) {
                    let _ = send.send(posted);
                }
                let answer = r#"{"rejected":[]}"#;
                let _ = stream
                    .write_all(
                        format!(
                            "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{answer}",
                            answer.len()
                        )
                        .as_bytes(),
                    )
                    .await;
            });
        }
    });
    (address, posted)
}

/// The pushers the homeserver keeps for the account of `app`.
async fn pushers(lab: &str, app: &App) -> Vec<serde_json::Value> {
    let said: serde_json::Value = reqwest::Client::new()
        .get(format!("{lab}/_matrix/client/v3/pushers"))
        .bearer_auth(token(app))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    said["pushers"].as_array().cloned().unwrap_or_default()
}

/// A device that asked to be woken is woken: the homeserver posts to the gateway which
/// event in which room, and nothing of what was said, but the tag of the account the app
/// made the pusher with. Asked to stop, it stops.
#[tokio::test(flavor = "multi_thread")]
#[allow(clippy::too_many_lines)] // one story, told in order
async fn a_pusher_has_the_homeserver_knock_at_the_gateway() {
    let Some(lab) = lab_url() else { return };
    let dir = tempfile::tempdir().unwrap();
    let store = StoreConfig {
        base: dir.path().to_str().unwrap().to_owned(),
        key: None,
    };
    let run = common::run();
    let (okke_name, pien_name) = (format!("okke{run}"), format!("pien{run}"));
    register(&lab, &okke_name, "okke-secret-1").await;
    let pien_id = register(&lab, &pien_name, "pien-secret-1").await;
    let (okke, _okke_sub, mut okke_rooms) =
        syncing(&store, &lab, &okke_name, "okke-secret-1").await;
    let (pien, _pien_sub, _pien_rooms) = syncing(&store, &lab, &pien_name, "pien-secret-1").await;

    let (gateway, mut posted) = listening_gateway().await;
    // A key of this run's own: a homeserver may take a key away from whoever had it before
    // (`append` false, as Synapse does), and the soak runs this test in three strands at once.
    let pushkey = format!("piens-phone-{run}");
    // Asked twice, there is still one. The second time with a tag for the account, as an
    // app that is woken for several accounts through one key gives it (iOS): it goes into
    // the pusher's data, in the place of none.
    let tag = "5e0b9a7c41d2";
    for account in [None, Some(tag)] {
        pien.set_pusher(
            &gateway,
            "net.oele.smaltino",
            &pushkey,
            "Pien's phone",
            "nl",
            account,
        )
        .await
        .unwrap();
    }
    let kept = pushers(&lab, &pien).await;
    assert_eq!(kept.len(), 1, "{kept:?}");
    assert_eq!(kept[0]["pushkey"], pushkey);
    assert_eq!(kept[0]["app_id"], "net.oele.smaltino");
    // (What other apps list the pusher as: the app's name, written as it is shown.)
    assert_eq!(kept[0]["app_display_name"], "Smaltino", "{kept:?}");
    assert_eq!(kept[0]["kind"], "http");
    assert_eq!(kept[0]["data"]["account"], tag, "{kept:?}");
    // What the settings ask, to say whether push works: this key yes, another not.
    assert!(
        pien.has_pusher("net.oele.smaltino", &pushkey)
            .await
            .unwrap()
    );
    assert!(
        !pien
            .has_pusher("net.oele.smaltino", "someone-elses")
            .await
            .unwrap()
    );
    assert!(!pien.has_pusher("another.app", &pushkey).await.unwrap());
    assert_eq!(kept[0]["data"]["url"], gateway.as_str());
    assert_eq!(kept[0]["data"]["format"], "event_id_only");

    let room = okke
        .create_room(Some("Glazes"), &[pien_id.to_string()], false, None)
        .await
        .unwrap();
    pien.join_room(&room).await.unwrap();
    wait_for(&mut okke_rooms, "pien in the room", |rooms| {
        find(rooms, &room)
            .filter(|r| r.member_count == 2)
            .map(|_| ())
    })
    .await;
    let (on_items, mut okke_items) = channel::<Vec<TimelineItem>>();
    let okke_timeline = okke.open_timeline(&room, on_items).await.unwrap();
    okke_timeline
        .send_text("the celadon came out well")
        .await
        .unwrap();
    wait_for(&mut okke_items, "okke's message sent", |items| {
        sent_message(items, "the celadon came out well")
    })
    .await;

    // The lab's Synapse runs where this machine's own addresses are not; the lab's
    // asaroton does not federate, and then calls no gateway (its issue 52).
    if !common::known_issue("lab-server-cannot-reach-this-machine")
        && !common::known_issue("asaroton#52")
    {
        // The knock for a message in this room (one for the invitation, which is of
        // the room too but before she was in it, may come first on some servers).
        // (Not soon, under load: asaroton pushes for one event after the other, and in
        // the first pass of a soak it came 40 to 50 s after the message; asaroton-ops
        // issue 66.)
        let knock = tokio::time::timeout(TIMEOUT * 3, async {
            loop {
                let posted = posted.recv().await.expect("the gateway stopped listening");
                if posted["notification"]["room_id"] == room.as_str() {
                    break posted;
                }
            }
        })
        .await
        .expect("the homeserver never knocked at the gateway for the message");
        let notification = &knock["notification"];
        assert!(
            notification["event_id"]
                .as_str()
                .is_some_and(|id| id.starts_with('$')),
            "{notification}"
        );
        assert_eq!(notification["devices"][0]["pushkey"], pushkey);
        assert_eq!(notification["devices"][0]["app_id"], "net.oele.smaltino");
        // The account's tag comes along, for the gateway to pass on to the device.
        assert_eq!(
            notification["devices"][0]["data"]["account"], tag,
            "{notification}"
        );
        // Only where to look: not who said what.
        assert!(notification.get("content").is_none(), "{notification}");
        assert!(notification.get("sender").is_none(), "{notification}");
    }

    pien.remove_pusher("net.oele.smaltino", &pushkey)
        .await
        .unwrap();
    assert_eq!(pushers(&lab, &pien).await, Vec::<serde_json::Value>::new());
    assert!(
        !pien
            .has_pusher("net.oele.smaltino", &pushkey)
            .await
            .unwrap()
    );
}

/// The gateway's next knock for an event of `kind` in `room`, the others passed over.
async fn knock(
    posted: &mut tokio::sync::mpsc::UnboundedReceiver<serde_json::Value>,
    room: &str,
    kind: &str,
) -> serde_json::Value {
    let started = std::time::Instant::now();
    let knocked = tokio::time::timeout(TIMEOUT * 3, async {
        loop {
            let knocked = posted.recv().await.expect("the gateway stopped listening");
            if knocked["notification"]["room_id"] == room && knocked["notification"]["type"] == kind
            {
                break knocked;
            }
        }
    })
    .await
    .unwrap_or_else(|_| panic!("the homeserver never knocked at the gateway for {kind}"));
    eprintln!(
        "{:>6} ms  the knock for {kind} in {room}",
        started.elapsed().as_millis()
    );
    knocked
}

/// A browser's pusher (Web Push): the homeserver keeps the browser's subscription with it,
/// passes it on to the gateway with each knock, and with it the names of the room and of who
/// wrote, which the browser's notification says.
#[tokio::test(flavor = "multi_thread")]
async fn a_browser_s_pusher_carries_its_subscription_and_the_names() {
    let Some(lab) = lab_url() else { return };
    let dir = tempfile::tempdir().unwrap();
    let store = StoreConfig {
        base: dir.path().to_str().unwrap().to_owned(),
        key: None,
    };
    let run = common::run();
    let (tijs_name, sanne_name) = (format!("webtijs{run}"), format!("websanne{run}"));
    register(&lab, &tijs_name, "tijs-secret-1").await;
    let sanne_id = register(&lab, &sanne_name, "sanne-secret-1").await;
    let (tijs, _tijs_sub, mut tijs_rooms) =
        syncing(&store, &lab, &tijs_name, "tijs-secret-1").await;
    let (sanne, _sanne_sub, _sanne_rooms) =
        syncing(&store, &lab, &sanne_name, "sanne-secret-1").await;
    tijs.set_display_name("Tijs").await.unwrap();

    let (gateway, mut posted) = listening_gateway().await;
    // The browser's key ends in this run's own characters: a homeserver may take a key away
    // from whoever had it before (`append` false, as Synapse does), and the soak runs this test
    // in three strands at the same moment.
    let browser_key =
        "BCVxsr7N_eNgVRqvHtD0zTZsEc6-VV-JvLexhqUzORcxaOzi6-AYWXvTBHm4bjyPjs7Vd8pZGH6SRpkNtoIAiw4";
    let key = &format!("{}{run}", &browser_key[..browser_key.len() - run.len()]);
    let (endpoint, auth) = (
        "https://push.example/send/sanne-browser",
        "BTBZMqHH6r4Tts7J_aSIgg",
    );
    for _ in 0..2 {
        sanne
            .set_web_pusher(
                &gateway,
                "net.oele.smaltino.web",
                endpoint,
                key,
                auth,
                "smaltino in Firefox",
                "en",
            )
            .await
            .unwrap();
    }
    let kept = pushers(&lab, &sanne).await;
    assert_eq!(kept.len(), 1, "{kept:?}");
    assert_eq!(kept[0]["pushkey"], *key);
    assert_eq!(kept[0]["app_id"], "net.oele.smaltino.web");
    assert_eq!(kept[0]["app_display_name"], "Smaltino", "{kept:?}");
    assert_eq!(kept[0]["data"]["url"], gateway.as_str());
    assert_eq!(kept[0]["data"]["endpoint"], endpoint);
    assert_eq!(kept[0]["data"]["auth"], auth);
    // Not "event ID only": the names are wanted.
    assert!(kept[0]["data"].get("format").is_none(), "{kept:?}");
    assert!(
        sanne
            .has_pusher("net.oele.smaltino.web", key)
            .await
            .unwrap()
    );

    let room = tijs
        .create_room(Some("Kiln"), &[sanne_id.to_string()], false, None)
        .await
        .unwrap();
    // The invitation knocks first (as `.m.rule.invite_for_me` has it), with the room's
    // name: an invitation the browser says as one.
    if !common::known_issue("lab-server-cannot-reach-this-machine") {
        let invited = knock(&mut posted, &room, "m.room.member").await;
        let notification = &invited["notification"];
        assert_eq!(notification["user_is_target"], true, "{notification}");
        assert_eq!(
            notification["content"]["membership"], "invite",
            "{notification}"
        );
        assert_eq!(notification["room_name"], "Kiln", "{notification}");
    }
    sanne.join_room(&room).await.unwrap();
    wait_for(&mut tijs_rooms, "sanne in the room", |rooms| {
        find(rooms, &room)
            .filter(|r| r.member_count == 2)
            .map(|_| ())
    })
    .await;
    let (on_items, mut tijs_items) = channel::<Vec<TimelineItem>>();
    let tijs_timeline = tijs.open_timeline(&room, on_items).await.unwrap();
    tijs_timeline.send_text("cone 6 reached").await.unwrap();
    wait_for(&mut tijs_items, "tijs's message sent", |items| {
        sent_message(items, "cone 6 reached")
    })
    .await;

    if !common::known_issue("lab-server-cannot-reach-this-machine") {
        let knocked = knock(&mut posted, &room, "m.room.message").await;
        let notification = &knocked["notification"];
        assert_eq!(notification["room_name"], "Kiln", "{notification}");
        assert_eq!(
            notification["sender_display_name"], "Tijs",
            "{notification}"
        );
        let device = &notification["devices"][0];
        assert_eq!(device["pushkey"], *key);
        assert_eq!(device["data"]["endpoint"], endpoint);
        assert_eq!(device["data"]["auth"], auth);
    }

    sanne
        .remove_pusher("net.oele.smaltino.web", key)
        .await
        .unwrap();
    assert_eq!(pushers(&lab, &sanne).await, Vec::<serde_json::Value>::new());
}

/// The code and the link in a lab mail.
fn code_and_link(mail: &str) -> (String, String) {
    let code = mail
        .lines()
        .find_map(|line| line.strip_prefix("The code is: "))
        .expect("a code in the mail")
        .trim()
        .to_owned();
    let link = mail
        .lines()
        .find(|line| line.starts_with("http"))
        .expect("a link in the mail")
        .trim()
        .to_owned();
    (code, link)
}

/// Email addresses on the account: one added with the code from its mail, one by the link
/// in it, after the password; one taken off. What can go wrong on the way says so.
#[tokio::test(flavor = "multi_thread")]
async fn email_addresses_are_added_by_code_or_link_and_taken_off() {
    let Some(lab) = lab_url() else { return };
    if common::known_issue("lab-server-sends-no-mail") {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let store = StoreConfig {
        base: dir.path().to_str().unwrap().to_owned(),
        key: None,
    };
    let run = common::run();
    let (name, other_name) = (format!("mailer{run}"), format!("mailother{run}"));
    register(&lab, &name, "mailer-secret-1").await;
    register(&lab, &other_name, "mailother-secret-1").await;
    let (app, _sub, _rooms) = syncing(&store, &lab, &name, "mailer-secret-1").await;
    let (other, _other_sub, _other_rooms) =
        syncing(&store, &lab, &other_name, "mailother-secret-1").await;
    let [first, second, third] =
        ["first", "second", "third"].map(|which| format!("{name}.{which}@example.org"));

    let none = app.email_addresses().await.unwrap();
    assert_eq!(none.addresses, Vec::<String>::new());
    assert!(none.can_change);
    assert!(matches!(
        app.add_email(&first, None, "mailer-secret-1").await,
        Err(Error::NoEmailCode)
    ));
    assert!(matches!(
        app.send_email_code("not an address").await,
        Err(Error::NotAnEmail)
    ));

    // By the code: a wrong one, then the right one with a wrong password, then the password.
    app.send_email_code(&first).await.unwrap();
    let (code, _) = code_and_link(&common::mail_to(&first).await);
    let wrong = if code == "000000" { "111111" } else { "000000" };
    assert!(matches!(
        app.add_email(&first, Some(wrong.to_owned()), "mailer-secret-1")
            .await,
        Err(Error::WrongEmailCode)
    ));
    assert!(matches!(
        app.add_email(&first, Some(code.clone()), "not-the-password")
            .await,
        Err(Error::WrongPassword)
    ));
    // (The code again, as a screen gives it again: it was taken already.)
    app.add_email(&first, Some(code), "mailer-secret-1")
        .await
        .unwrap();
    assert_eq!(
        app.email_addresses().await.unwrap().addresses,
        std::slice::from_ref(&first)
    );

    // An address is on one account only.
    assert!(matches!(
        other.send_email_code(&first).await,
        Err(Error::EmailInUse)
    ));

    // By the link, opened as from the mail.
    app.send_email_code(&second).await.unwrap();
    let (_, link) = code_and_link(&common::mail_to(&second).await);
    let opened = reqwest::get(&link).await.unwrap();
    assert!(opened.status().is_success(), "{}", opened.status());
    app.add_email(&second, None, "mailer-secret-1")
        .await
        .unwrap();

    // Not confirmed yet, and a second mail asked for too soon.
    app.send_email_code(&third).await.unwrap();
    assert!(matches!(
        app.add_email(&third, None, "mailer-secret-1").await,
        Err(Error::EmailNotConfirmed)
    ));
    assert!(matches!(
        app.send_email_code(&third).await,
        Err(Error::EmailTooSoon)
    ));

    app.remove_email(&first).await.unwrap();
    assert_eq!(app.email_addresses().await.unwrap().addresses, [second]);
}

/// Who is in a call in a room is part of what the list of rooms says about it: there as
/// soon as someone joins the call from any app, gone when they leave it.
#[tokio::test(flavor = "multi_thread")]
async fn the_list_of_rooms_says_who_is_in_a_call() {
    let Some(lab) = lab_url() else { return };
    let dir = tempfile::tempdir().unwrap();
    let store = StoreConfig {
        base: dir.path().to_str().unwrap().to_owned(),
        key: None,
    };
    let run = common::run();
    let (vera_name, wout_name) = (format!("incallvera{run}"), format!("incallwout{run}"));
    let vera_id = register(&lab, &vera_name, "vera-secret-1").await;
    let wout_id = register(&lab, &wout_name, "wout-secret-1").await;
    let (vera, _vera_sub, _vera_rooms) = syncing(&store, &lab, &vera_name, "vera-secret-1").await;
    let (wout, _wout_sub, mut wout_rooms) =
        syncing(&store, &lab, &wout_name, "wout-secret-1").await;
    let room = vera
        .create_room(Some("Firing"), &[wout_id.to_string()], true, None)
        .await
        .unwrap();
    wout.join_room(&room).await.unwrap();
    wait_for(
        &mut wout_rooms,
        "the room at wout, nobody in a call",
        |rooms| {
            find(rooms, &room)
                .filter(|r| r.membership == Membership::Joined && r.in_call.is_empty())
                .map(|_| ())
        },
    )
    .await;

    // Vera joins the call the way a call app does: an event of her own in the room's
    // state, for her device, that says so for an hour unless she takes it back.
    let device = vera.session().matrix.meta.device_id.to_string();
    let hers = format!(
        "{lab}/_matrix/client/v3/rooms/{room}/state/org.matrix.msc3401.call.member/_{vera_id}_{device}"
    );
    let put = |content: serde_json::Value| {
        let (hers, token) = (hers.clone(), token(&vera));
        async move {
            let answer = reqwest::Client::new()
                .put(hers)
                .bearer_auth(token)
                .json(&content)
                .send()
                .await
                .unwrap();
            assert!(answer.status().is_success(), "{}", answer.status());
        }
    };
    put(serde_json::json!({
        "application": "m.call", "call_id": "", "scope": "m.room", "device_id": device,
        "expires": 3_600_000,
        "focus_active": { "type": "livekit", "focus_selection": "oldest_membership" },
        "foci_preferred": [{ "type": "livekit", "livekit_service_url": "https://sfu.example", "livekit_alias": room }],
    }))
    .await;
    let seen = wait_for(&mut wout_rooms, "vera in the call, at wout", |rooms| {
        find(rooms, &room)
            .filter(|r| !r.in_call.is_empty())
            .map(|r| r.in_call.clone())
    })
    .await;
    assert_eq!(seen.len(), 1);
    assert_eq!(seen[0].user_id, vera_id.as_str());

    // She leaves it: the event is emptied, and nobody is in a call.
    put(serde_json::json!({})).await;
    wait_for(&mut wout_rooms, "the call over, at wout", |rooms| {
        find(rooms, &room)
            .filter(|r| r.in_call.is_empty())
            .map(|_| ())
    })
    .await;
}

/// Gives `app`'s account a new identity, with the password where the server asks for it.
async fn start_over(app: &App, password: &str) {
    match app.reset_identity().await.unwrap() {
        IdentityReset::Done => {}
        IdentityReset::Password => app
            .confirm_identity_reset(Some(password.to_owned()))
            .await
            .unwrap(),
        IdentityReset::Approval { url } => {
            panic!("the lab signs in with passwords, yet asks for approval at {url}")
        }
    }
}

/// Whether the message with `text` is among `items`, carrying `shield`.
fn marked(items: &[TimelineItem], text: &str, shield: Option<Shield>) -> bool {
    items.iter().any(|item| {
        matches!(item, TimelineItem::Event { shield: carried, .. }
            if text_of(item) == Some(text) && *carried == shield)
    })
}

/// A message from a device its owner never verified carries a shield; one from a device
/// that is verified does not. Someone whose identity changes is listed for the room, and
/// is no longer once that is taken note of. Someone who was verified and whose identity
/// changes is listed as such, their messages carry a shield of their own, and they are no
/// longer listed once the verification is withdrawn.
#[tokio::test(flavor = "multi_thread")]
#[allow(clippy::too_many_lines)] // one story, told in order
async fn shields_and_identities_that_changed() {
    let Some(lab) = lab_url() else { return };
    let dir = tempfile::tempdir().unwrap();
    let store = StoreConfig {
        base: dir.path().to_str().unwrap().to_owned(),
        key: None,
    };
    let run = common::run();
    let (tamsin_name, ugo_name) = (format!("tamsin{run}"), format!("ugo{run}"));
    register(&lab, &tamsin_name, "tamsin-secret-1").await;
    let ugo_id = register(&lab, &ugo_name, "ugo-secret-1").await;
    let (tamsin, _tamsin_sub, _tamsin_rooms) =
        syncing(&store, &lab, &tamsin_name, "tamsin-secret-1").await;
    let (ugo, _ugo_sub, mut ugo_rooms) = syncing(&store, &lab, &ugo_name, "ugo-secret-1").await;
    for (app, what) in [
        (&tamsin, "tamsin's device verified"),
        (&ugo, "ugo's device verified"),
    ] {
        let (_sub, mut trust) = security(app);
        wait_for(&mut trust, what, is_trusted).await;
    }
    let room_id = api_create_encrypted_room(&lab, &token(&tamsin), "Shields", &ugo_id).await;
    wait_for(&mut ugo_rooms, "the invitation", |rooms| {
        find(rooms, &room_id).map(|_| ())
    })
    .await;
    ugo.join_room(&room_id).await.unwrap();

    // A second device of Ugo's, which he never verifies.
    let (second, _second_sub, mut second_rooms) =
        syncing(&store, &lab, &ugo_name, "ugo-secret-1").await;
    wait_for(
        &mut second_rooms,
        "the room on the second device",
        |rooms| {
            find(rooms, &room_id)
                .filter(|room| room.membership == Membership::Joined)
                .map(|_| ())
        },
    )
    .await;

    let (on_items, _ugo_items) = channel::<Vec<TimelineItem>>();
    let ugo_timeline = ugo.open_timeline(&room_id, on_items).await.unwrap();
    let (on_items, _second_items) = channel::<Vec<TimelineItem>>();
    let second_timeline = second.open_timeline(&room_id, on_items).await.unwrap();
    // Tamsin speaks first, which has her look up Ugo's devices: a message from a device she
    // does not know has a shield of its own.
    let (on_items, mut tamsin_items) = channel::<Vec<TimelineItem>>();
    let tamsin_timeline = tamsin.open_timeline(&room_id, on_items).await.unwrap();
    tamsin_timeline.send_text("hello both").await.unwrap();
    wait_for(&mut tamsin_items, "tamsin's message sent", |items| {
        is_sent(items, "hello both")
    })
    .await;
    wait_until_known(&tamsin, &second).await;
    ugo_timeline
        .send_text("from the first device")
        .await
        .unwrap();
    second_timeline
        .send_text("from the second device")
        .await
        .unwrap();
    wait_for(
        &mut tamsin_items,
        "a shield on the second device's message alone",
        |items| {
            (marked(items, "from the first device", None)
                && marked(
                    items,
                    "from the second device",
                    Some(Shield::UnverifiedDevice),
                ))
            .then_some(())
        },
    )
    .await;

    // Ugo starts over with a new identity: Tamsin, who never verified him, is told.
    let (on_changes, mut identity_changes) = channel::<Vec<IdentityChange>>();
    let _changes = tamsin
        .subscribe_identity_changes(&room_id, on_changes)
        .unwrap();
    start_over(&ugo, "ugo-secret-1").await;
    let ugo_change = wait_for(&mut identity_changes, "ugo's identity changed", |changed| {
        changed
            .iter()
            .find(|change| change.person.user_id == ugo_id.as_str())
            .cloned()
    })
    .await;
    assert!(!ugo_change.was_verified, "{ugo_change:?}");
    tamsin.accept_identity(ugo_id.as_str()).await.unwrap();
    wait_for(
        &mut identity_changes,
        "ugo's new identity taken note of",
        |changed| changed.is_empty().then_some(()),
    )
    .await;

    // Tamsin verifies the new one, and Ugo starts over again.
    tamsin
        .client()
        .encryption()
        .get_user_identity(&ugo_id)
        .await
        .unwrap()
        .expect("ugo's identity known")
        .verify()
        .await
        .unwrap();
    // Only once Tamsin's device holds Ugo's identity as verified is a change of it a
    // verification that no longer holds; before that it is a change like the first.
    let started = std::time::Instant::now();
    while !tamsin
        .client()
        .encryption()
        .get_user_identity(&ugo_id)
        .await
        .unwrap()
        .is_some_and(|identity| identity.is_verified())
    {
        assert!(
            started.elapsed() < TIMEOUT,
            "tamsin never held ugo as verified"
        );
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    start_over(&ugo, "ugo-secret-1").await;
    let ugo_change = wait_for(
        &mut identity_changes,
        "ugo's verified identity changed",
        |changed| {
            changed
                .iter()
                .find(|change| change.person.user_id == ugo_id.as_str())
                .cloned()
        },
    )
    .await;
    assert!(ugo_change.was_verified, "{ugo_change:?}");
    // The SDK judges a message key once, as it arrives: one Ugo made before starting over
    // keeps the verdict it had. Someone who starts over has new devices with new keys; here
    // the device is the same, so its key is made anew.
    ugo.client()
        .get_room(&matrix_sdk::ruma::RoomId::parse(&room_id).unwrap())
        .unwrap()
        .discard_room_key()
        .await
        .unwrap();
    ugo_timeline
        .send_text("after starting over again")
        .await
        .unwrap();
    wait_for(
        &mut tamsin_items,
        "the shield of a changed identity",
        |items| {
            (marked(
                items,
                "after starting over again",
                Some(Shield::IdentityChanged),
            ))
            .then_some(())
        },
    )
    .await;
    tamsin.withdraw_verification(ugo_id.as_str()).await.unwrap();
    wait_for(
        &mut identity_changes,
        "the verification withdrawn",
        |changed| changed.is_empty().then_some(()),
    )
    .await;

    for app in [second, ugo, tamsin] {
        app.logout().await.unwrap();
    }
}

/// A ring that is not answered, because the one who called gave up, is a missed call;
/// nothing is missed before then.
#[tokio::test(flavor = "multi_thread")]
async fn a_ring_given_up_is_a_missed_call() {
    use smaltino_core::{CallStatus, CallUpdate};
    let Some(lab) = lab_url() else { return };
    let dir = tempfile::tempdir().unwrap();
    let store = StoreConfig {
        base: dir.path().to_str().unwrap().to_owned(),
        key: None,
    };
    let run = common::run();
    let (zora_name, abel_name) = (format!("misszora{run}"), format!("missabel{run}"));
    let zora_id = register(&lab, &zora_name, "zora-secret-1").await;
    let abel_id = register(&lab, &abel_name, "abel-secret-1").await;
    let (zora, _zora_sub, _zora_rooms) = syncing(&store, &lab, &zora_name, "zora-secret-1").await;
    let (abel, _abel_sub, mut abel_rooms) =
        syncing(&store, &lab, &abel_name, "abel-secret-1").await;
    let room = zora
        .create_room(Some("Kiln"), &[abel_id.to_string()], true, None)
        .await
        .unwrap();
    abel.join_room(&room).await.unwrap();
    wait_for(&mut abel_rooms, "the room at abel", |rooms| {
        find(rooms, &room)
            .filter(|r| r.membership == Membership::Joined)
            .map(|_| ())
    })
    .await;
    let (to_rings, mut abel_rings) = common::collecting::<Vec<smaltino_core::Ring>>();
    let _ringing = abel.subscribe_rings(to_rings);
    let (to_missed, mut abel_missed) = common::collecting::<smaltino_core::Ring>();
    let _missing = abel.subscribe_missed_calls(to_missed);

    let (to_zora, mut zora_heard) = common::collecting::<CallUpdate>();
    let Ok(zoras) = zora.join_call(&room, to_zora).await else {
        eprintln!("SKIPPED: this homeserver offers no calls");
        return;
    };
    let joined = wait_for(&mut zora_heard, "zora joined, or told why not", |all| {
        all.iter().find_map(|u| match u {
            CallUpdate::Status {
                status: CallStatus::Joined,
            } => Some(true),
            CallUpdate::Ended { problem: Some(_) } => Some(false),
            _ => None,
        })
    })
    .await;
    if !joined {
        eprintln!("SKIPPED: this homeserver offers no calls");
        return;
    }
    wait_for(&mut abel_rings, "a ring at abel", |all| {
        all.last().and_then(|rings| rings.first().cloned())
    })
    .await;
    // Not missed while it rings.
    assert!(abel_missed.borrow().is_empty());
    // Zora gives up: the ring stops, and it was missed, from her.
    zoras.leave();
    let missed = wait_for(&mut abel_missed, "a missed call at abel", |all| {
        all.first().cloned()
    })
    .await;
    assert_eq!(missed.room_id, room);
    assert_eq!(missed.caller.user_id, zora_id.as_str());
    wait_for(&mut abel_rings, "the ring gone", |all| {
        all.last().filter(|rings| rings.is_empty()).map(|_| ())
    })
    .await;
}

/// A ring answered from its notification, by its event, before the device's sync brought
/// it: an iPhone woken for the notification's "Answer" joins the room's call before its
/// core has heard the ring (3 December 2026). The ring never rings there afterwards, and is
/// no missed call when it runs out; one that was not answered rings, and is missed.
#[tokio::test(flavor = "multi_thread")]
async fn a_ring_answered_by_its_event_before_it_is_heard_never_rings() {
    let Some(lab) = lab_url() else { return };
    let now = || {
        u64::try_from(
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_millis(),
        )
        .unwrap()
    };
    let dir = tempfile::tempdir().unwrap();
    let store = StoreConfig {
        base: dir.path().to_str().unwrap().to_owned(),
        key: None,
    };
    let (writer, reader, _reader_sub, _) = Box::pin(writer_and_reader(
        &lab,
        (&store, &store),
        ("answeruma", "answervic"),
        "Lathe",
        false,
    ))
    .await;
    let (to_rings, mut rings) = common::collecting::<Vec<smaltino_core::Ring>>();
    let _ringing = reader.subscribe_rings(to_rings);
    let (to_missed, mut missed) = common::collecting::<smaltino_core::Ring>();
    let _missing = reader.subscribe_missed_calls(to_missed);
    let room = writer
        .app
        .client()
        .get_room(&matrix_sdk::ruma::RoomId::parse(&writer.room).unwrap())
        .unwrap();
    let send = |content: serde_json::Value| {
        let room = room.clone();
        async move {
            room.send_raw("org.matrix.msc4075.rtc.notification", content)
                .await
                .unwrap()
                .response
                .event_id
                .to_string()
        }
    };
    let everyone = serde_json::json!({ "room": true });

    // Out of sight, the device does not sync: the ring comes meanwhile, and is answered
    // from its notification, by its event.
    reader.pause().await.unwrap();
    let answered = send(word_of_a_call("ring", &everyone, now(), 30_000)).await;
    reader.dismiss_ring_event(&writer.room, &answered).unwrap();
    reader.resume().await.unwrap();

    // Another, which nobody answers, after it, from the one who calls in the call: it
    // rings, and once they leave it, it is missed. The one before has come by long since.
    in_call_by_state(&room, writer.id.as_str()).await;
    let other = send(word_of_a_call("ring", &everyone, now(), 30_000)).await;
    wait_for(&mut rings, "the other ring", |all| {
        all.iter()
            .flatten()
            .find(|ring| ring.event_id == other)
            .map(|_| ())
    })
    .await;
    out_of_call_by_state(&room, writer.id.as_str()).await;
    wait_for(&mut missed, "the other ring, missed", |all| {
        all.iter().find(|ring| ring.event_id == other).map(|_| ())
    })
    .await;
    assert!(
        !rings
            .borrow()
            .iter()
            .flatten()
            .any(|ring| ring.event_id == answered),
        "the ring answered from its notification rang"
    );
    assert!(
        !missed.borrow().iter().any(|ring| ring.event_id == answered),
        "the ring answered from its notification was missed"
    );
}

/// A ring that is on while the app pauses: the app lets go of its stores, and can no longer
/// read who is in the call. That is not taken for the one who called having given up: an
/// iPhone woken out of sight heard a ring, paused again, and six seconds later said the
/// ring, still on, was a missed call; declined from its notification a moment after, it
/// counted all the same (a test, 3 December 2026). Back, the ring is still on.
#[tokio::test(flavor = "multi_thread")]
async fn a_ring_is_not_missed_while_the_app_is_paused() {
    let Some(lab) = lab_url() else { return };
    let now = || {
        u64::try_from(
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_millis(),
        )
        .unwrap()
    };
    let dir = tempfile::tempdir().unwrap();
    let store = StoreConfig {
        base: dir.path().to_str().unwrap().to_owned(),
        key: None,
    };
    let (writer, reader, _reader_sub, _) = Box::pin(writer_and_reader(
        &lab,
        (&store, &store),
        ("pausedwes", "pausedxia"),
        "Kettle",
        false,
    ))
    .await;
    let (to_rings, mut rings) = common::collecting::<Vec<smaltino_core::Ring>>();
    let _ringing = reader.subscribe_rings(to_rings);
    let (to_missed, missed) = common::collecting::<smaltino_core::Ring>();
    let _missing = reader.subscribe_missed_calls(to_missed);
    let client = writer.app.client();
    let room = client
        .get_room(&matrix_sdk::ruma::RoomId::parse(&writer.room).unwrap())
        .unwrap();

    // The one who calls is in the call, by a membership in the room's state, and rings.
    in_call_by_state(&room, writer.id.as_str()).await;
    let everyone = serde_json::json!({ "room": true });
    let rung = room
        .send_raw(
            "org.matrix.msc4075.rtc.notification",
            word_of_a_call("ring", &everyone, now(), 40_000),
        )
        .await
        .unwrap()
        .response
        .event_id
        .to_string();
    wait_for(&mut rings, "the ring", |all| {
        all.last()
            .and_then(|on| on.iter().find(|ring| ring.event_id == rung))
            .map(|_| ())
    })
    .await;

    // Paused for longer than the one who called may be missing from the call.
    reader.pause().await.unwrap();
    tokio::time::sleep(Duration::from_secs(10)).await;
    assert!(
        missed.borrow().is_empty(),
        "a ring said to be missed while the app was paused"
    );
    reader.resume().await.unwrap();
    tokio::time::sleep(Duration::from_secs(3)).await;
    assert!(missed.borrow().is_empty(), "a ring missed after the resume");
    assert!(
        rings
            .borrow()
            .last()
            .is_some_and(|on| on.iter().any(|ring| ring.event_id == rung)),
        "the ring is no longer on after the resume"
    );
}

/// How the call stands that the word of a call `event_id` started, as its item says it.
fn call_standing(items: &[TimelineItem], event_id: &str) -> Option<smaltino_core::CallStanding> {
    items.iter().find_map(|item| match item {
        TimelineItem::Event {
            event_id: Some(id),
            body: EventBody::Call { standing },
            ..
        } if id == event_id => Some(*standing),
        _ => None,
    })
}

/// The word that someone started a call says how the call stands, as it goes on: while it
/// is on, that it started (and the apps offer the way into it); once it is over, that it
/// ended, and how long it lasted; a ring nobody answered, unanswered for the one who rang
/// and missed for the one it rang for. Before, it said for ever that someone started a call,
/// and nothing that it had stopped. The calls are made of
/// memberships in the room's state, as calls kept them before sticky events (MSC3401), with
/// no SFU: so on any homeserver.
#[tokio::test(flavor = "multi_thread")]
#[allow(clippy::too_many_lines)] // one story, told in order
async fn the_word_of_a_call_says_how_the_call_stands() {
    use smaltino_core::CallStanding;
    let Some(lab) = lab_url() else { return };
    let now = || {
        u64::try_from(
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_millis(),
        )
        .unwrap()
    };
    let dir = tempfile::tempdir().unwrap();
    let store = StoreConfig {
        base: dir.path().to_str().unwrap().to_owned(),
        key: None,
    };
    let (mut writer, reader, _reader_sub, _) = Box::pin(writer_and_reader(
        &lab,
        (&store, &store),
        ("callword", "callhear"),
        "Bell",
        false,
    ))
    .await;
    let (on_items, mut items) = channel::<Vec<TimelineItem>>();
    let _timeline = reader.open_timeline(&writer.room, on_items).await.unwrap();
    let room_id = matrix_sdk::ruma::RoomId::parse(&writer.room).unwrap();
    let room = writer.app.client().get_room(&room_id).unwrap();
    let readers_room = reader.client().get_room(&room_id).unwrap();
    let reader_id = reader.client().user_id().unwrap().to_owned();
    let everyone = serde_json::json!({ "room": true });
    let send = |kind: &'static str| {
        let (room, everyone) = (room.clone(), everyone.clone());
        async move {
            room.send_raw(
                "org.matrix.msc4075.rtc.notification",
                word_of_a_call(kind, &everyone, now(), 30_000),
            )
            .await
            .unwrap()
            .response
            .event_id
            .to_string()
        }
    };

    // A call told of in the room: on while the writer is in it, with a later word of the
    // same call; once he has left, over, and how long it lasted.
    let joining = std::time::Instant::now();
    in_call_by_state(&room, writer.id.as_str()).await;
    let joined = std::time::Instant::now();
    let told = send("notification").await;
    wait_for(&mut items, "the call on, at the reader", |all| {
        (call_standing(all, &told) == Some(CallStanding::Ongoing)).then_some(())
    })
    .await;
    let again = send("notification").await;
    wait_for(
        &mut items,
        "only the later word of the call on, at the reader",
        |all| {
            (call_standing(all, &again) == Some(CallStanding::Ongoing)
                && call_standing(all, &told) == Some(CallStanding::Started))
            .then_some(())
        },
    )
    .await;
    tokio::time::sleep(Duration::from_millis(1_500)).await;
    let leaving = std::time::Instant::now();
    out_of_call_by_state(&room, writer.id.as_str()).await;
    let left = std::time::Instant::now();
    let ended = wait_for(
        &mut items,
        "the call over, at the reader",
        |all| match call_standing(all, &again) {
            Some(CallStanding::Ended { duration_ms }) => Some(duration_ms),
            _ => None,
        },
    )
    .await;
    let ended = ended.expect("how long the call lasted");
    // By the server's clock, from his join to his leave: each stamped while its request was
    // under way here, so between the least and the most that can have passed from one to the
    // other here (a millisecond either way for the server's rounding). Not about what passed
    // from one answer to the other: a homeserver slow to answer (a full check on a busy
    // desktop, 23 December 2026) stamped a leave 1.8 s before it answered, 5 s after it was
    // asked.
    let lasted = Duration::from_millis(ended);
    let ms = Duration::from_millis(1);
    assert!(
        leaving.duration_since(joined) <= lasted + ms
            && lasted <= left.duration_since(joining) + ms,
        "the call lasted {lasted:?} by its word; between {:?} and {:?} here",
        leaving.duration_since(joined),
        left.duration_since(joining)
    );
    assert_eq!(
        call_standing(&items.borrow(), &told),
        Some(CallStanding::Started),
        "the earlier word of the call"
    );
    wait_for(&mut writer.items, "the call over, at the writer", |all| {
        (call_standing(all, &again)
            == Some(CallStanding::Ended {
                duration_ms: Some(ended),
            }))
        .then_some(())
    })
    .await;

    // A ring nobody answers: on while it rings; once the one who rang gave up, unanswered
    // for him, and missed for the one it rang for. The call before is over still.
    in_call_by_state(&room, writer.id.as_str()).await;
    let rung = send("ring").await;
    wait_for(&mut items, "the ring on, at the reader", |all| {
        (call_standing(all, &rung) == Some(CallStanding::Ongoing)).then_some(())
    })
    .await;
    out_of_call_by_state(&room, writer.id.as_str()).await;
    wait_for(&mut items, "the ring missed, at the reader", |all| {
        (call_standing(all, &rung) == Some(CallStanding::Missed)).then_some(())
    })
    .await;
    wait_for(
        &mut writer.items,
        "the ring unanswered, at the writer",
        |all| (call_standing(all, &rung) == Some(CallStanding::Unanswered)).then_some(()),
    )
    .await;
    assert_eq!(
        call_standing(&items.borrow(), &again),
        Some(CallStanding::Ended {
            duration_ms: Some(ended)
        }),
        "the call before"
    );

    // A ring answered: the reader joins, then both leave. Over, at both, with how long.
    in_call_by_state(&room, writer.id.as_str()).await;
    let answered = send("ring").await;
    wait_for(&mut items, "the ring on, at the reader", |all| {
        (call_standing(all, &answered) == Some(CallStanding::Ongoing)).then_some(())
    })
    .await;
    in_call_by_state(&readers_room, reader_id.as_str()).await;
    tokio::time::sleep(Duration::from_millis(1_000)).await;
    out_of_call_by_state(&room, writer.id.as_str()).await;
    // (Still on, with the reader in it.)
    tokio::time::sleep(Duration::from_millis(1_000)).await;
    assert_eq!(
        call_standing(&items.borrow(), &answered),
        Some(CallStanding::Ongoing),
        "the call with the reader still in it"
    );
    out_of_call_by_state(&readers_room, reader_id.as_str()).await;
    let talked =
        wait_for(
            &mut items,
            "the answered call over, at the reader",
            |all| match call_standing(all, &answered) {
                Some(CallStanding::Ended {
                    duration_ms: Some(ms),
                }) => Some(ms),
                _ => None,
            },
        )
        .await;
    assert!(talked >= 1_500, "the answered call lasted {talked} ms");
    wait_for(
        &mut writer.items,
        "the answered call over, at the writer",
        |all| {
            (call_standing(all, &answered)
                == Some(CallStanding::Ended {
                    duration_ms: Some(talked),
                }))
            .then_some(())
        },
    )
    .await;
}

/// Puts the device of `room`'s client in the room's call by a membership in its state, as
/// calls did before sticky events (MSC3401), with nothing else of a call: no SFU is asked.
/// The membership's event ID.
async fn in_call_by_state(room: &matrix_sdk::Room, user_id: &str) -> String {
    let device = room.client().device_id().unwrap().to_string();
    room.send_state_event_raw(
        "org.matrix.msc3401.call.member",
        &format!("_{user_id}_{device}"),
        serde_json::json!({
            "application": "m.call", "call_id": "", "scope": "m.room", "device_id": device,
            "expires": 3_600_000,
            "focus_active": { "type": "livekit", "focus_selection": "oldest_membership" },
            "foci_preferred": [{
                "type": "livekit", "livekit_service_url": "https://sfu.example",
                "livekit_alias": room.room_id().as_str(),
            }],
        }),
    )
    .await
    .unwrap()
    .event_id
    .to_string()
}

/// Takes the device of `room`'s client out of the room's call ([`in_call_by_state`]). The
/// event ID of its leave.
async fn out_of_call_by_state(room: &matrix_sdk::Room, user_id: &str) -> String {
    let device = room.client().device_id().unwrap().to_string();
    room.send_state_event_raw(
        "org.matrix.msc3401.call.member",
        &format!("_{user_id}_{device}"),
        serde_json::json!({}),
    )
    .await
    .unwrap()
    .event_id
    .to_string()
}

/// A membership of a call in the accepted format (`m.rtc.member`, MSC4143) puts a device in
/// the call only where the homeserver keeps sticky events (MSC4354); elsewhere the server
/// keeps it as an ordinary event, which no client counts, and the word of a call goes by
/// that as the room does. The lab's Synapse advertises `org.matrix.msc4143.stable` with
/// `org.matrix.msc4354` false: there a ring beside such a membership alone is missed, and no
/// part of a call that someone starts after it. The word took a membership without its
/// `sticky` field for a decrypted one, in the call for up to an hour: the ring said that it
/// was missed only as "call ended" (seen against the lab's Synapse, 2026-12-08), and that its
/// call was going on while the reader was in a call of his own. Where sticky events are kept
/// (asaroton), the call that such a membership makes is on while it lasts, one who answers it
/// late is in it, and it lasted from its first join, which in an encrypted room is read from
/// the membership decrypted. In a room without encryption, and in an encrypted one.
#[allow(clippy::too_many_lines)] // one story, told in order
async fn a_ring_beside_a_membership_in_the_accepted_format(encrypted: bool) {
    use smaltino_core::CallStanding;
    use vermiculatum::{Slot, sticky};
    /// How long the writer's membership is sticky where the server keeps it so: longer than
    /// the test.
    const STICKY: Duration = Duration::from_secs(600);
    /// For how long after a ring an answer is part of its call by its time alone
    /// (`JOIN_SLACK_MS` in `call_items.rs`).
    const JOIN_SLACK: Duration = Duration::from_secs(10);
    let Some(lab) = lab_url() else { return };
    let sticky_events = common::has_sticky_events(&lab).await;
    let now = || {
        u64::try_from(
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_millis(),
        )
        .unwrap()
    };
    let dir = tempfile::tempdir().unwrap();
    let store = StoreConfig {
        base: dir.path().to_str().unwrap().to_owned(),
        key: None,
    };
    // (Both variants run side by side in one program, which has one `run`.)
    let variant = if encrypted { "e" } else { "p" };
    let (writer, reader, _reader_sub, mut reader_rooms) = Box::pin(writer_and_reader(
        &lab,
        (&store, &store),
        (&format!("ordmemw{variant}"), &format!("ordmemr{variant}")),
        "Vestibule",
        encrypted,
    ))
    .await;
    let (on_items, mut items) = channel::<Vec<TimelineItem>>();
    let _timeline = reader.open_timeline(&writer.room, on_items).await.unwrap();
    let room_id = matrix_sdk::ruma::RoomId::parse(&writer.room).unwrap();
    let room = writer.app.client().get_room(&room_id).unwrap();
    let readers_room = reader.client().get_room(&room_id).unwrap();
    let reader_id = reader.client().user_id().unwrap().to_string();
    let everyone = serde_json::json!({ "room": true });
    let in_call = |rooms: &Vec<RoomSummary>| {
        find(rooms, &writer.room).map(|r| {
            r.in_call
                .iter()
                .map(|p| p.user_id.clone())
                .collect::<Vec<_>>()
        })
    };

    // The writer joins in the accepted format, as a client that leaves the room's state does,
    // and rings.
    let device = writer.app.session().matrix.meta.device_id.to_string();
    let member_id = sticky::new_member_id();
    let join = sticky::join_content(
        writer.id.as_str(),
        &device,
        &member_id,
        &Slot::room_call(),
        &[],
        Some("m.video"),
    );
    // (Times taken around what is sent: the server's clock, the same as this one, stamps
    // each event in between.)
    let joining = std::time::Instant::now();
    room.send_raw(sticky::STABLE_EVENT_TYPE, join)
        .with_sticky_duration(STICKY)
        .await
        .unwrap();
    let joined = std::time::Instant::now();
    let rung = room
        .send_raw(
            "org.matrix.msc4075.rtc.notification",
            word_of_a_call("ring", &everyone, now(), 30_000),
        )
        .await
        .unwrap()
        .response
        .event_id
        .to_string();
    let ring_sent = std::time::Instant::now();
    if sticky_events {
        wait_for(&mut items, "the ring on, at the reader", |all| {
            (call_standing(all, &rung) == Some(CallStanding::Ongoing)).then_some(())
        })
        .await;
        wait_for(
            &mut reader_rooms,
            "the writer in the call, in the reader's list",
            |rooms| in_call(rooms).filter(|people| *people == [writer.id.to_string()]),
        )
        .await;
    } else {
        // (Said once the moments in which a call's first membership may follow its word
        // are over.)
        let settled = wait_for(&mut items, "the ring settled, at the reader", |all| {
            call_standing(all, &rung).filter(|standing| *standing != CallStanding::Started)
        })
        .await;
        assert_eq!(
            settled,
            CallStanding::Missed,
            "a ring beside a membership that is an ordinary event, at the reader"
        );
        assert_eq!(
            in_call(&reader_rooms.borrow()),
            Some(Vec::new()),
            "who is in the call, in the reader's list"
        );
    }

    // The reader calls in the room's state, when an answer is no longer part of the ring's
    // call by its time alone.
    let until_past = (JOIN_SLACK + Duration::from_secs(1)).saturating_sub(ring_sent.elapsed());
    tokio::time::sleep(until_past).await;
    let answering = std::time::Instant::now();
    in_call_by_state(&readers_room, &reader_id).await;
    let answered = std::time::Instant::now();
    wait_for(
        &mut reader_rooms,
        "the reader in the call, in his list",
        |rooms| in_call(rooms).filter(|people| people.contains(&reader_id)),
    )
    .await;
    if sticky_events {
        assert_eq!(
            call_standing(&items.borrow(), &rung),
            Some(CallStanding::Ongoing),
            "the ring, answered late"
        );
    } else {
        // (Its item is looked at again within moments of the reader's membership.)
        let said_on = tokio::time::timeout(
            Duration::from_secs(3),
            wait_for(&mut items, "the ring said to be on", |all| {
                (call_standing(all, &rung) == Some(CallStanding::Ongoing)).then_some(())
            }),
        )
        .await;
        assert!(
            said_on.is_err(),
            "the ring said that its call was going on, with the reader in a call of his own"
        );
    }
    // He says that he is in a call: the ring's, where the writer's membership counts.
    let told = readers_room
        .send_raw(
            "org.matrix.msc4075.rtc.notification",
            word_of_a_call("notification", &everyone, now(), 30_000),
        )
        .await
        .unwrap()
        .response
        .event_id
        .to_string();
    wait_for(&mut items, "the reader's word on, at the reader", |all| {
        (call_standing(all, &told) == Some(CallStanding::Ongoing)).then_some(())
    })
    .await;
    assert_eq!(
        call_standing(&items.borrow(), &rung),
        Some(if sticky_events {
            CallStanding::Started
        } else {
            CallStanding::Missed
        }),
        "the ring, beside the reader's word"
    );

    // Both leave, the writer as he joined.
    let leave = sticky::leave_content(&Slot::room_call(), &member_id);
    room.send_raw(sticky::STABLE_EVENT_TYPE, leave)
        .with_sticky_duration(STICKY)
        .await
        .unwrap();
    tokio::time::sleep(Duration::from_millis(500)).await;
    let leaving = std::time::Instant::now();
    out_of_call_by_state(&readers_room, &reader_id).await;
    let left = std::time::Instant::now();
    let lasted =
        wait_for(
            &mut items,
            "the reader's call over, at the reader",
            |all| match call_standing(all, &told) {
                Some(CallStanding::Ended { duration_ms }) => Some(duration_ms),
                _ => None,
            },
        )
        .await
        .expect("how long the call lasted");
    let lasted = Duration::from_millis(lasted);
    // From the writer's join where his membership counts, else from the reader's: the
    // reader's own call, which he was in alone.
    let (from, after) = if sticky_events {
        (joining, joined)
    } else {
        (answering, answered)
    };
    // (A millisecond either way for the server's rounding.)
    let ms = Duration::from_millis(1);
    assert!(
        leaving.duration_since(after) <= lasted + ms && lasted <= left.duration_since(from) + ms,
        "the call lasted {lasted:?} by its word; between {:?} and {:?} here",
        leaving.duration_since(after),
        left.duration_since(from)
    );
    assert_eq!(
        call_standing(&items.borrow(), &rung),
        Some(if sticky_events {
            CallStanding::Started
        } else {
            CallStanding::Missed
        }),
        "the ring, after both left"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_ring_beside_a_membership_in_the_accepted_format_goes_by_what_the_server_keeps() {
    Box::pin(a_ring_beside_a_membership_in_the_accepted_format(false)).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn an_encrypted_ring_beside_a_membership_in_the_accepted_format_goes_by_what_the_server_keeps()
 {
    Box::pin(a_ring_beside_a_membership_in_the_accepted_format(true)).await;
}

/// A ring whose caller hung up while the app was away (paused, as iOS has it out of sight,
/// or not started) comes in with what became of it once the app is back: it never rings,
/// and is a missed call at once. An iPhone opened after Element X had hung up rang again,
/// with its sound, "phonetest is calling", and said the call was missed only some seconds
/// later (build 1238, 3 December 2026). One whose caller is still in the call when the app
/// is back rings.
#[tokio::test(flavor = "multi_thread")]
#[allow(clippy::too_many_lines)] // one story, told in order
async fn a_ring_whose_caller_left_while_the_app_was_away_never_rings() {
    let Some(lab) = lab_url() else { return };
    let now = || {
        u64::try_from(
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_millis(),
        )
        .unwrap()
    };
    let dir = tempfile::tempdir().unwrap();
    let store = StoreConfig {
        base: dir.path().to_str().unwrap().to_owned(),
        key: None,
    };
    let (writer, reader, _reader_sub, _) = Box::pin(writer_and_reader(
        &lab,
        (&store, &store),
        ("awayyara", "awayzeno"),
        "Saggar",
        false,
    ))
    .await;
    let (to_rings, rings) = common::collecting::<Vec<smaltino_core::Ring>>();
    let _ringing = reader.subscribe_rings(to_rings);
    let (to_missed, mut missed) = common::collecting::<smaltino_core::Ring>();
    let _missing = reader.subscribe_missed_calls(to_missed);
    let room = writer
        .app
        .client()
        .get_room(&matrix_sdk::ruma::RoomId::parse(&writer.room).unwrap())
        .unwrap();
    let send_ring = || {
        let room = room.clone();
        let everyone = serde_json::json!({ "room": true });
        async move {
            room.send_raw(
                "org.matrix.msc4075.rtc.notification",
                word_of_a_call("ring", &everyone, now(), 90_000),
            )
            .await
            .unwrap()
            .response
            .event_id
            .to_string()
        }
    };
    let rang = |event_id: &str| {
        rings
            .borrow()
            .iter()
            .flatten()
            .any(|ring| ring.event_id == event_id)
    };

    // Away, the device does not sync: the one who calls joins, rings, and hangs up.
    reader.pause().await.unwrap();
    in_call_by_state(&room, writer.id.as_str()).await;
    let over = send_ring().await;
    tokio::time::sleep(Duration::from_secs(2)).await;
    out_of_call_by_state(&room, writer.id.as_str()).await;
    tokio::time::sleep(Duration::from_secs(1)).await;
    // Back, as from the ring's notification: its room opens, and brings what was said there.
    let back = std::time::Instant::now();
    reader.resume().await.unwrap();
    let (on_items, _items) = channel::<Vec<TimelineItem>>();
    let _timeline = reader.open_timeline(&writer.room, on_items).await.unwrap();
    wait_for(&mut missed, "the ring that was over, missed", |all| {
        all.iter().find(|ring| ring.event_id == over).map(|_| ())
    })
    .await;
    eprintln!(
        "{:>6} ms  back, and the call missed",
        back.elapsed().as_millis()
    );
    assert!(
        back.elapsed() < Duration::from_secs(5),
        "said missed only after {:?}",
        back.elapsed()
    );
    // Some more time, for a ring that would still come.
    tokio::time::sleep(Duration::from_secs(3)).await;
    assert!(
        !rang(&over),
        "the ring that was over rang: {:?}",
        rings.borrow()
    );

    // Away again: the one who calls rings and stays. Back, it rings.
    reader.pause().await.unwrap();
    in_call_by_state(&room, writer.id.as_str()).await;
    let on = send_ring().await;
    tokio::time::sleep(Duration::from_secs(2)).await;
    reader.resume().await.unwrap();
    let mut rings_now = rings.clone();
    wait_for(&mut rings_now, "the ring still on, ringing", |all| {
        all.last()
            .and_then(|on_now| on_now.iter().find(|ring| ring.event_id == on))
            .map(|_| ())
    })
    .await;
    out_of_call_by_state(&room, writer.id.as_str()).await;
    wait_for(&mut missed, "the ring given up, missed", |all| {
        all.iter().find(|ring| ring.event_id == on).map(|_| ())
    })
    .await;

    // Rung with the app on screen, which leaves it ringing; the one who calls hangs up
    // meanwhile. Back, the ring is over with the first answer of the sync, before the app
    // would show or sound it again (`rings_looked_at`), and missed. (Element X gave up on
    // a ring an iPhone had left ringing, and the app opened again rang on for five seconds:
    // the Element X peer, 3 December 2026.)
    in_call_by_state(&room, writer.id.as_str()).await;
    let left_on = send_ring().await;
    wait_for(&mut rings_now, "the ring, on screen", |all| {
        all.last()
            .and_then(|on_now| on_now.iter().find(|ring| ring.event_id == left_on))
            .map(|_| ())
    })
    .await;
    reader.pause().await.unwrap();
    out_of_call_by_state(&room, writer.id.as_str()).await;
    tokio::time::sleep(Duration::from_secs(1)).await;
    let back = std::time::Instant::now();
    reader.resume().await.unwrap();
    let still = reader.rings_looked_at().await;
    eprintln!(
        "{:>6} ms  back, and the rings looked at: {} still on",
        back.elapsed().as_millis(),
        still.len()
    );
    assert!(
        still.iter().all(|ring| ring.event_id != left_on),
        "back, the ring whose caller left meanwhile was still on once looked at"
    );
    wait_for(&mut missed, "the ring left on, missed", |all| {
        all.iter().find(|ring| ring.event_id == left_on).map(|_| ())
    })
    .await;
    assert!(
        back.elapsed() < Duration::from_secs(5),
        "said missed only after {:?}",
        back.elapsed()
    );
}

/// What became of a ring, as a device woken for it reads it in the time it has
/// (`ring_end`, for iOS's extension for notifications, which has some thirty seconds and no
/// sync): the one who called gave up, the user answered on another device, or declined
/// there; or nothing yet, when its time is up. Each is read at the device's first look that
/// the homeserver answers with it, and it looks every second: an iPhone out of sight and
/// locked kept the ring's notification until the ring's own time was up, half a minute and
/// more after the one who called had hung up, because nothing of a leave is pushed (3
/// December 2026). In a plain room, and in an encrypted one, where the ring and the decline
/// are encrypted. Memberships through the API: no SFU, both lab servers.
///
/// The device asks through a lab proxy, which shows its looks ([`read_at_its_first_look`]).
/// That each was read within four seconds of happening, as this test said before, failed
/// where the lab's homeserver itself was slow to answer: in full checks on a busy desktop
/// one look's questions took 7 s and over 8 s (23 December 2026).
#[tokio::test(flavor = "multi_thread")]
async fn a_woken_device_reads_what_became_of_a_ring() {
    for encrypted in [false, true] {
        Box::pin(what_became_of_a_ring(encrypted)).await;
    }
}

#[allow(clippy::too_many_lines)] // one story, told in order
async fn what_became_of_a_ring(encrypted: bool) {
    use smaltino_core::{RingEnd, ring_end};
    let Some(lab) = lab_url() else { return };
    let now = || {
        u64::try_from(
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_millis(),
        )
        .unwrap()
    };
    let dir = tempfile::tempdir().unwrap();
    let store = StoreConfig {
        base: dir.path().to_str().unwrap().to_owned(),
        key: None,
    };
    let names = if encrypted {
        ("endsara", "endtomas")
    } else {
        ("endulla", "endvito")
    };
    let (writer, reader, _reader_sub, _) = Box::pin(writer_and_reader(
        &lab,
        (&store, &store),
        names,
        "Glaze",
        encrypted,
    ))
    .await;
    let room_id = matrix_sdk::ruma::RoomId::parse(&writer.room).unwrap();
    let at_writer = writer.app.client().get_room(&room_id).unwrap();
    let at_reader = reader.client().get_room(&room_id).unwrap();
    let reader_id = reader.user_id().to_owned();
    // The woken device asks through a proxy, which shows its looks.
    let proxy = Proxy::start(&lab);
    let mut session = reader.session().clone();
    session.homeserver = proxy.url().to_owned();
    let what = if encrypted { "encrypted" } else { "plain" };
    let send_ring = || {
        let room = at_writer.clone();
        let everyone = serde_json::json!({ "room": true });
        async move {
            room.send_raw(
                "org.matrix.msc4075.rtc.notification",
                word_of_a_call("ring", &everyone, now(), 90_000),
            )
            .await
            .unwrap()
            .response
            .event_id
            .to_string()
        }
    };
    // Looks at the ring `event_id` for `seconds` in a task of its own, as the extension does.
    let watch = |event_id: String, seconds: u64| {
        let (session, room) = (session.clone(), writer.room.clone());
        tokio::spawn(async move {
            let began = std::time::Instant::now();
            let end = ring_end(&session, &room, &event_id, Duration::from_secs(seconds)).await;
            (end, began.elapsed())
        })
    };
    // What it read, and how long after `done` it was (for the log: how long depends on how
    // quickly the homeserver answers, which `read_at_its_first_look` leaves out).
    let read = |looking: tokio::task::JoinHandle<(RingEnd, Duration)>, done: std::time::Instant| async move {
        let (end, _) = looking.await.unwrap();
        (end, done.elapsed())
    };

    // The one who called gives up: given up.
    in_call_by_state(&at_writer, writer.id.as_str()).await;
    let ring = send_ring().await;
    let began = last_through(&proxy).await;
    let looking = watch(ring, 25);
    tokio::time::sleep(Duration::from_secs(2)).await;
    assert!(
        !looking.is_finished(),
        "{what}: over before anything happened"
    );
    let left = out_of_call_by_state(&at_writer, writer.id.as_str()).await;
    let done = std::time::Instant::now();
    let (end, after) = read(looking, done).await;
    eprintln!(
        "{:>6} ms  {what}: {end:?}, after the one who called left",
        after.as_millis()
    );
    assert_eq!(end, RingEnd::GivenUp, "{what}");
    let given_up = format!("{what}, given up");
    read_at_its_first_look(&proxy, began, ("state", &literally(&left)), &given_up).await;

    // The user answers on another device: answered.
    in_call_by_state(&at_writer, writer.id.as_str()).await;
    let ring = send_ring().await;
    let began = last_through(&proxy).await;
    let looking = watch(ring, 25);
    tokio::time::sleep(Duration::from_secs(2)).await;
    assert!(
        !looking.is_finished(),
        "{what}: over before it was answered"
    );
    let joined = in_call_by_state(&at_reader, &reader_id).await;
    let done = std::time::Instant::now();
    let (end, after) = read(looking, done).await;
    eprintln!(
        "{:>6} ms  {what}: {end:?}, after the user joined",
        after.as_millis()
    );
    assert_eq!(end, RingEnd::Answered, "{what}");
    let answered = format!("{what}, answered");
    read_at_its_first_look(&proxy, began, ("state", &literally(&joined)), &answered).await;
    out_of_call_by_state(&at_reader, &reader_id).await;

    // The user declines on another device: declined.
    let ring = send_ring().await;
    let began = last_through(&proxy).await;
    let looking = watch(ring.clone(), 25);
    tokio::time::sleep(Duration::from_secs(2)).await;
    assert!(
        !looking.is_finished(),
        "{what}: over before it was declined"
    );
    reader
        .decline_ring_event(&writer.room, &ring)
        .await
        .unwrap();
    let done = std::time::Instant::now();
    let (end, after) = read(looking, done).await;
    eprintln!(
        "{:>6} ms  {what}: {end:?}, after the user declined",
        after.as_millis()
    );
    assert_eq!(end, RingEnd::Declined, "{what}");
    // (The decline relates to the ring, in the clear in an encrypted room too.)
    let decline = format!(r#""m\.relates_to"\s*:\s*\{{[^{{}}]*"{}""#, literally(&ring));
    let declined = format!("{what}, declined");
    read_at_its_first_look(&proxy, began, ("messages", &decline), &declined).await;

    // Nothing happens: still on when the time is up, and not before.
    let ring = send_ring().await;
    let (end, took) = watch(ring, 5).await.unwrap();
    assert_eq!(end, RingEnd::Unknown, "{what}");
    assert!(
        took >= Duration::from_millis(4_900),
        "{what}: gave up after {took:?}"
    );
    out_of_call_by_state(&at_writer, writer.id.as_str()).await;
}

/// The number of the latest request that passed `proxy` so far: each that comes later has a
/// higher one.
async fn last_through(proxy: &Proxy) -> u64 {
    let passed = proxy.log(&serde_json::json!({})).await;
    passed.last().map_or(0, |passed| passed.id)
}

/// `text` as a regular expression that finds it (`scripts/lab-proxy.py` takes Python's).
fn literally(text: &str) -> String {
    text.chars()
        .flat_map(|c| {
            (!c.is_ascii_alphanumeric())
                .then_some('\\')
                .into_iter()
                .chain([c])
        })
        .collect()
}

/// That a device woken for a ring (`ring_end`, asking through `proxy` after its request
/// numbered `began`) read what became of it at the first look that showed it: none of its
/// looks but the last had both its questions answered, with `sign.1` (a regular expression)
/// in the answer to the one about the room's `sign.0` (`state` or `messages`). Not the
/// first look asked after the change: a homeserver may answer one without it for a moment
/// (the lab's Synapse did, for a decline, with the room's latest events asked after the
/// decline had its answer). And that each look came within seconds of the one before it
/// being over, which is what it takes when the homeserver answers at once. The time the
/// homeserver takes to answer is its own, and not counted against the device: a look is two
/// questions (the room's state and its latest events), asked side by side, and the next is
/// asked a second (`LOOK_EVERY`) after both are answered or given up on (`ONE_QUESTION`,
/// eight seconds).
async fn read_at_its_first_look(proxy: &Proxy, began: u64, sign: (&str, &str), what: &str) {
    /// An answer the proxy passed on this long after the question may have come too late:
    /// the device may have given up on it a moment before.
    const IN_TIME_MS: u64 = 7_000;
    /// The longest from one look being over to the next one: a second, and the rest for a
    /// machine with much else to do.
    const BETWEEN_MS: u64 = 4_000;
    let (question, pattern) = sign;
    let passed = proxy
        .log_settled(&serde_json::json!({ "method": "GET", "since": began }))
        .await;
    let showing: Vec<u64> = proxy
        .log(&serde_json::json!({
            "method": "GET", "since": began, "response": pattern,
            "path": format!("/{question}(\\?|$)"),
        }))
        .await
        .iter()
        .map(|p| p.id)
        .collect();
    let looks = looks_among(&passed, what);
    let answered = |look: &[&Passed; 2]| {
        look.iter().all(|p| {
            p.state == "done"
                && p.status.is_some_and(|status| (200..300).contains(&status))
                && p.ms.is_some_and(|ms| ms < IN_TIME_MS)
        })
    };
    let showed =
        |look: &[&Passed; 2]| answered(look) && look.iter().any(|p| showing.contains(&p.id));
    // (At the proxy, in its milliseconds: when the look began, and when it was over, if it is.)
    let start = |look: &[&Passed; 2]| look.iter().map(|p| p.at).min().unwrap_or_default();
    let over = |look: &[&Passed; 2]| {
        look.iter()
            .map(|p| p.ms.map(|ms| p.at + ms))
            .collect::<Option<Vec<u64>>>()
            .and_then(|ends| ends.into_iter().max())
    };
    let listed = || {
        looks
            .iter()
            .map(|look| {
                let how = if showed(look) {
                    "showed it"
                } else if answered(look) {
                    "answered"
                } else {
                    "not answered"
                };
                let questions = look
                    .iter()
                    .map(|p| format!("{} {:?} {:?} ms", p.state, p.status, p.ms))
                    .collect::<Vec<_>>();
                format!("{how} at {} ms: {}", start(look), questions.join(", "))
            })
            .collect::<Vec<_>>()
            .join("\n")
    };
    let Some((_last, before)) = looks.split_last() else {
        panic!("{what}: no look at all: {passed:#?}");
    };
    eprintln!(
        "           {what}: {} looks, {} of them showed it",
        looks.len(),
        looks.iter().filter(|look| showed(look)).count()
    );
    assert!(
        !before.iter().any(showed),
        "{what}: a look that showed it did not read it:\n{}",
        listed()
    );
    for pair in looks.windows(2) {
        if let Some(over) = over(&pair[0]) {
            let between = start(&pair[1]).saturating_sub(over);
            assert!(
                between <= BETWEEN_MS,
                "{what}: {between} ms from one look to the next:\n{}",
                listed()
            );
        }
    }
}

/// The looks of a woken device at a ring among the requests `passed`, in order: each its
/// question of the room's state and of its latest events, asked side by side.
fn looks_among<'a>(passed: &'a [Passed], what: &str) -> Vec<[&'a Passed; 2]> {
    let asked = |ending: &str| -> Vec<&Passed> {
        passed
            .iter()
            .filter(|p| {
                p.path
                    .split('?')
                    .next()
                    .is_some_and(|path| path.ends_with(ending))
            })
            .collect()
    };
    let (states, latest) = (asked("/state"), asked("/messages"));
    assert_eq!(
        states.len(),
        latest.len(),
        "{what}: not as many questions of the room's state as of its latest events: {passed:#?}"
    );
    states
        .into_iter()
        .zip(latest)
        .map(|(a, b)| [a, b])
        .collect()
}

/// A call whose memberships are sticky events alone (MSC4354), as the reference client can
/// make one, with nothing of it in the room's state, is a call all the same. Whoever it
/// rings is rung until the one who called leaves: smaltino read who is in a call from the
/// room's state only, took the caller for gone, and stopped the ring after six seconds as
/// given up (2026-12-01). The room list says that the call is going on, and that it is over
/// once the caller has left. And a membership that is never taken back, as of a device that
/// went away, goes from the list when it runs out, with nothing else happening in the room.
/// In a room without encryption, and in an encrypted one, where the membership can come
/// before its key.
#[allow(clippy::too_many_lines)] // one story, told in order
async fn a_call_in_sticky_events_alone(encrypted: bool) {
    use futures_util::StreamExt;
    use vermiculatum::{Format, Slot, call::Event, notification::Kind, upkeep::Status};
    /// How long the membership of a device that goes away is sticky.
    const STICKY_MS: u64 = 10_000;
    let Some(lab) = lab_url() else { return };
    if !common::advertises(&lab, "org.matrix.msc4354").await {
        eprintln!("SKIPPED: this homeserver has no sticky events");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let store = StoreConfig {
        base: dir.path().to_str().unwrap().to_owned(),
        key: None,
    };
    let run = common::run();
    // (Both variants run side by side in one program, which has one `run`.)
    let variant = if encrypted { "e" } else { "p" };
    let (xena_name, yuri_name) = (
        format!("onlyxena{variant}{run}"),
        format!("onlyyuri{variant}{run}"),
    );
    let xena_id = register(&lab, &xena_name, "xena-secret-1").await;
    let yuri_id = register(&lab, &yuri_name, "yuri-secret-1").await;
    let (xena, _xena_sub, _xena_rooms) = syncing(&store, &lab, &xena_name, "xena-secret-1").await;
    let (yuri, _yuri_sub, mut yuri_rooms) =
        syncing(&store, &lab, &yuri_name, "yuri-secret-1").await;
    let room_id = xena
        .create_room(Some("Frit"), &[yuri_id.to_string()], encrypted, None)
        .await
        .unwrap();
    yuri.join_room(&room_id).await.unwrap();
    wait_for(
        &mut yuri_rooms,
        "the room at yuri, nobody in a call",
        |rooms| {
            find(rooms, &room_id)
                .filter(|r| r.membership == Membership::Joined && r.in_call.is_empty())
                .map(|_| ())
        },
    )
    .await;
    let (to_rings, mut yuri_rings) = collecting::<Vec<smaltino_core::Ring>>();
    let _ringing = yuri.subscribe_rings(to_rings);
    let (to_missed, mut yuri_missed) = collecting::<smaltino_core::Ring>();
    let _missing = yuri.subscribe_missed_calls(to_missed);

    // Xena calls, her membership a sticky event, and rings him.
    let room = xena
        .client()
        .get_room(<&matrix_sdk::ruma::RoomId>::try_from(room_id.as_str()).unwrap())
        .expect("the room, at xena");
    let mut config = vermiculatum_matrix_sdk::default_config(&room)
        .await
        .unwrap();
    config.membership = Format::Sticky;
    config.notify = Some(Kind::Ring);
    let mut xenas =
        match vermiculatum_matrix_sdk::join(&room, Slot::room_call(), Some(config)).await {
            Ok(call) => call,
            Err(e) => {
                eprintln!("SKIPPED: this homeserver offers no calls ({e})");
                return;
            }
        };
    // (She is told that she is in it and that she has joined in either order.)
    tokio::time::timeout(TIMEOUT, async {
        let (mut joined, mut in_it) = (false, false);
        while let Some(event) = xenas.events().next().await {
            match event {
                Event::Status(Status::Joined) => joined = true,
                Event::Status(Status::Failed(kind)) => panic!("xena's call failed: {kind:?}"),
                Event::Members(members) => {
                    in_it = members.iter().any(|m| m.user_id == xena_id.as_str());
                }
                _ => {}
            }
            if joined && in_it {
                return;
            }
        }
        panic!("xena's call ended");
    })
    .await
    .expect("xena in her call, as she sees it");
    // Nothing of it is in the room's state.
    let state: serde_json::Value = reqwest::Client::new()
        .get(format!("{lab}/_matrix/client/v3/rooms/{room_id}/state"))
        .bearer_auth(token(&xena))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let in_state = state.as_array().unwrap().iter().any(|event| {
        event["type"] == "org.matrix.msc3401.call.member"
            && event["content"].as_object().is_some_and(|c| !c.is_empty())
    });
    assert!(!in_state, "{state}");

    // Yuri is rung, and his list says that she is in a call.
    let ring = wait_for(&mut yuri_rings, "the ring at yuri", |all| {
        all.last().and_then(|rings| rings.first().cloned())
    })
    .await;
    assert_eq!(ring.caller.user_id, xena_id.as_str());
    assert!(ring.rings);
    let seen = wait_for(
        &mut yuri_rooms,
        "xena in the call, in yuri's list",
        |rooms| {
            find(rooms, &room_id)
                .filter(|r| !r.in_call.is_empty())
                .map(|r| r.in_call.clone())
        },
    )
    .await;
    assert_eq!(seen.len(), 1, "{seen:?}");
    assert_eq!(seen[0].user_id, xena_id.as_str());
    // It rings on, past the moments in which the one who called may be missing from it.
    tokio::time::sleep(Duration::from_secs(10)).await;
    let ringing = yuri_rings
        .borrow()
        .last()
        .is_some_and(|rings| rings.iter().any(|r| r.event_id == ring.event_id));
    assert!(ringing, "the ring stopped while xena was in the call");
    assert!(yuri_missed.borrow().is_empty());

    // She gives up: the ring stops and was missed, and the list says no call.
    xenas.leave().await.expect("xena leaves her call");
    let missed = wait_for(&mut yuri_missed, "a missed call at yuri", |all| {
        all.first().cloned()
    })
    .await;
    assert_eq!(missed.event_id, ring.event_id);
    wait_for(&mut yuri_rings, "the ring gone", |all| {
        all.last().filter(|rings| rings.is_empty()).map(|_| ())
    })
    .await;
    wait_for(&mut yuri_rooms, "the call over, in yuri's list", |rooms| {
        find(rooms, &room_id)
            .filter(|r| r.in_call.is_empty())
            .map(|_| ())
    })
    .await;

    // A device of hers says that it is in the call, for a few seconds, and goes away
    // without a word. Nothing else happens in the room.
    let device = xena.session().matrix.meta.device_id.to_string();
    let member_id = vermiculatum::sticky::new_member_id();
    let content = vermiculatum::sticky::join_content(
        xena_id.as_str(),
        &device,
        &member_id,
        &Slot::room_call(),
        &[],
        Some("m.video"),
    );
    // (From before it is sent: the server's clock starts it no earlier.)
    let sent = std::time::Instant::now();
    let answer = reqwest::Client::new()
        .put(format!(
            "{lab}/_matrix/client/v3/rooms/{room_id}/send/{}/{member_id}?org.matrix.msc4354.sticky_duration_ms={STICKY_MS}",
            vermiculatum::sticky::EVENT_TYPE
        ))
        .bearer_auth(token(&xena))
        .json(&content)
        .send()
        .await
        .unwrap();
    assert!(answer.status().is_success(), "{}", answer.status());
    wait_for(
        &mut yuri_rooms,
        "xena in a call again, in yuri's list",
        |rooms| {
            find(rooms, &room_id)
                .filter(|r| r.in_call.iter().any(|p| p.user_id == xena_id.as_str()))
                .map(|_| ())
        },
    )
    .await;
    // It goes from the list when it runs out.
    wait_for(
        &mut yuri_rooms,
        "her membership run out, in yuri's list",
        |rooms| {
            find(rooms, &room_id)
                .filter(|r| r.in_call.is_empty())
                .map(|_| ())
        },
    )
    .await;
    let gone = sent.elapsed();
    eprintln!(
        "NOTED: a sticky membership of {STICKY_MS} ms went from the list {} ms after it was sent",
        gone.as_millis()
    );
    assert!(
        gone >= Duration::from_millis(STICKY_MS - 500),
        "gone after {gone:?}"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_call_in_sticky_events_alone_rings_and_is_listed() {
    Box::pin(a_call_in_sticky_events_alone(false)).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn an_encrypted_call_in_sticky_events_alone_rings_and_is_listed() {
    Box::pin(a_call_in_sticky_events_alone(true)).await;
}

/// Two devices in the call of a room: each is told of both of them, has a key of its own
/// to encrypt with and the other's to decrypt with, and can get into the SFU; and when one
/// leaves, the other is told so.
#[tokio::test(flavor = "multi_thread")]
#[allow(clippy::too_many_lines)]
async fn two_in_a_call_know_of_each_other_and_have_each_others_keys() {
    use smaltino_core::{CallStatus, CallUpdate};
    let Some(lab) = lab_url() else { return };
    let dir = tempfile::tempdir().unwrap();
    let store = StoreConfig {
        base: dir.path().to_str().unwrap().to_owned(),
        key: None,
    };
    let run = common::run();
    let (xena_name, yuri_name) = (format!("callxena{run}"), format!("callyuri{run}"));
    let xena_id = register(&lab, &xena_name, "xena-secret-1").await;
    let yuri_id = register(&lab, &yuri_name, "yuri-secret-1").await;
    let (xena, _xena_sub, _xena_rooms) = syncing(&store, &lab, &xena_name, "xena-secret-1").await;
    let (yuri, _yuri_sub, mut yuri_rooms) =
        syncing(&store, &lab, &yuri_name, "yuri-secret-1").await;
    let room = xena
        .create_room(Some("Wheel"), &[yuri_id.to_string()], true, None)
        .await
        .unwrap();
    yuri.join_room(&room).await.unwrap();
    wait_for(&mut yuri_rooms, "the room at yuri", |rooms| {
        find(rooms, &room)
            .filter(|r| r.membership == Membership::Joined)
            .map(|_| ())
    })
    .await;

    // What yuri is rung for, from before there is anything to ring for.
    let (to_rings, mut yuri_rings) = common::collecting::<Vec<smaltino_core::Ring>>();
    let _ringing = yuri.subscribe_rings(to_rings);

    let (to_xena, mut xena_heard) = common::collecting::<CallUpdate>();
    let xenas = match xena.join_call(&room, to_xena).await {
        Ok(call) => call,
        // A homeserver without an SFU has no calls to join: nothing to test against it.
        Err(e) if e.to_string().contains("transport") || e.to_string().contains("SFU") => {
            eprintln!("SKIPPED: this homeserver offers no calls ({e})");
            return;
        }
        Err(e) => panic!("xena could not join the call: {e}"),
    };
    // Joined; or told that this homeserver has no SFU, and then there is nothing to test.
    let joined = wait_for(&mut xena_heard, "xena joined, or told why not", |all| {
        all.iter().find_map(|u| match u {
            CallUpdate::Status {
                status: CallStatus::Joined,
            } => Some(true),
            // (A homeserver without an SFU, as the lab Synapse: the call ends at once.)
            CallUpdate::Ended { problem: Some(why) }
                if *why == smaltino_core::Error::NoCallServer.to_string() =>
            {
                Some(false)
            }
            _ => None,
        })
    })
    .await;
    if !joined {
        eprintln!("SKIPPED: this homeserver offers no calls");
        return;
    }
    // The list of rooms says so too, at the other.
    wait_for(
        &mut yuri_rooms,
        "xena in the call, in yuri's list",
        |rooms| {
            find(rooms, &room)
                .filter(|r| r.in_call.iter().any(|p| p.user_id == xena_id.as_str()))
                .map(|_| ())
        },
    )
    .await;
    // And yuri is rung: xena started the call, in a conversation of two.
    let ring = wait_for(&mut yuri_rings, "a ring at yuri", |all| {
        all.last().and_then(|rings| rings.first().cloned())
    })
    .await;
    assert_eq!(ring.room_id, room);
    assert_eq!(ring.caller.user_id, xena_id.as_str());
    assert!(ring.rings, "a conversation of two is rung, not merely told");
    assert_eq!(ring.room_name, "Wheel");
    let sfu = xenas.own_sfu().await.expect("a way into the SFU");
    assert!(sfu.url.starts_with("ws"), "{}", sfu.url);
    assert!(
        sfu.token.split('.').count() == 3,
        "not a token: {}",
        sfu.token
    );

    let (to_yuri, mut yuri_heard) = common::collecting::<CallUpdate>();
    let yuris = yuri.join_call(&room, to_yuri).await.unwrap();
    let both = |all: &Vec<CallUpdate>| {
        all.iter()
            .rev()
            .find_map(|u| match u {
                CallUpdate::Members { members, .. } => Some(members.clone()),
                _ => None,
            })
            .filter(|members| members.len() == 2)
    };
    let at_yuri = wait_for(&mut yuri_heard, "both in the call, at yuri", both).await;
    // Answered, it rings no more.
    wait_for(
        &mut yuri_rings,
        "the ring gone once yuri is in the call",
        |all| all.last().filter(|rings| rings.is_empty()).map(|_| ()),
    )
    .await;
    let at_xena = wait_for(&mut xena_heard, "both in the call, at xena", both).await;
    assert_eq!(
        at_xena
            .iter()
            .filter(|m| m.own)
            .map(|m| m.user_id.as_str())
            .collect::<Vec<_>>(),
        [xena_id.as_str()]
    );
    assert_eq!(
        at_yuri
            .iter()
            .filter(|m| m.own)
            .map(|m| m.user_id.as_str())
            .collect::<Vec<_>>(),
        [yuri_id.as_str()]
    );
    // The one who was there first is first.
    assert_eq!(at_yuri[0].user_id, xena_id.as_str());

    // Each has a key of its own, and the other's: the same bytes at both ends.
    let key_of = |whose: String, own: bool| {
        move |all: &Vec<CallUpdate>| {
            all.iter().rev().find_map(|u| match u {
                CallUpdate::Key { key } if key.user_id == whose && key.own == own => {
                    Some(key.clone())
                }
                _ => None,
            })
        }
    };
    let xenas_own = wait_for(
        &mut xena_heard,
        "xena's own key",
        key_of(xena_id.to_string(), true),
    )
    .await;
    let yuris_own = wait_for(
        &mut yuri_heard,
        "yuri's own key",
        key_of(yuri_id.to_string(), true),
    )
    .await;
    let xenas_at_yuri = wait_for(
        &mut yuri_heard,
        "xena's key, at yuri",
        key_of(xena_id.to_string(), false),
    )
    .await;
    let yuris_at_xena = wait_for(
        &mut xena_heard,
        "yuri's key, at xena",
        key_of(yuri_id.to_string(), false),
    )
    .await;
    assert!(!xenas_own.key.is_empty() && !xenas_own.identities.is_empty());
    // (A key is replaced when someone joins, so the latest of each is what must agree.)
    let latest_own = wait_for(&mut xena_heard, "xena's key as yuri has it", |all| {
        key_of(xena_id.to_string(), true)(all)
            .filter(|k| k.key == xenas_at_yuri.key && k.index == xenas_at_yuri.index)
    })
    .await;
    assert_eq!(latest_own.identities, xenas_at_yuri.identities);
    assert_eq!(yuris_at_xena.key, yuris_own.key);
    // Yuri's media comes from an SFU that xena can get into as well.
    let yuri_member = at_xena.iter().find(|m| !m.own).unwrap();
    assert!(
        xenas
            .sfu_of(&yuri_member.member_id)
            .await
            .unwrap()
            .is_some()
    );

    // Yuri leaves: told to yuri as the end, and to xena as one member fewer.
    yuris.leave();
    wait_for(&mut yuri_heard, "the end of the call, at yuri", |all| {
        all.iter()
            .any(|u| matches!(u, CallUpdate::Ended { problem: None }))
            .then_some(())
    })
    .await;
    wait_for(&mut xena_heard, "xena alone in the call", |all| {
        all.iter()
            .rev()
            .find_map(|u| match u {
                CallUpdate::Members { members, .. } => Some(members.len() == 1),
                _ => None,
            })
            .filter(|alone| *alone)
            .map(|_| ())
    })
    .await;
    drop(xenas);
    wait_for(
        &mut yuri_rooms,
        "nobody in the call, in yuri's list",
        |rooms| {
            find(rooms, &room)
                .filter(|r| r.in_call.is_empty())
                .map(|_| ())
        },
    )
    .await;
}

/// A raised hand and an emoji in a call, as Element Call has them (`gestures.rs`): seen by the
/// others in it and by whom they are of, an emoji for a moment; a hand by who joins later as
/// well, until it is lowered, or its owner leaves with it up. In the conversation and in the
/// list of rooms nothing shows of them.
#[tokio::test(flavor = "multi_thread")]
#[allow(clippy::too_many_lines)]
async fn hands_and_emoji_are_seen_in_a_call_and_nowhere_else() {
    use smaltino_core::{CallStatus, CallUpdate};
    let Some(lab) = lab_url() else { return };
    let dir = tempfile::tempdir().unwrap();
    let store = StoreConfig {
        base: dir.path().to_str().unwrap().to_owned(),
        key: None,
    };
    let run = common::run();
    let names = ["una", "vic", "wim", "xan"].map(|name| format!("hand{name}{run}"));
    let mut ids = Vec::new();
    for name in &names {
        ids.push(register(&lab, name, "hand-secret-1").await.to_string());
    }
    let (una, _una_sub, mut una_rooms) = syncing(&store, &lab, &names[0], "hand-secret-1").await;
    let (vic, _vic_sub, mut vic_rooms) = syncing(&store, &lab, &names[1], "hand-secret-1").await;
    let (wim, _wim_sub, mut wim_rooms) = syncing(&store, &lab, &names[2], "hand-secret-1").await;
    // (Not in the call.)
    let (xan, _xan_sub, mut xan_rooms) = syncing(&store, &lab, &names[3], "hand-secret-1").await;
    let room = una
        .create_room(Some("Kiln"), &ids[1..], true, None)
        .await
        .unwrap();
    for (app, rooms) in [
        (&vic, &mut vic_rooms),
        (&wim, &mut wim_rooms),
        (&xan, &mut xan_rooms),
    ] {
        app.join_room(&room).await.unwrap();
        wait_for(rooms, "the room", |rooms| {
            find(rooms, &room)
                .filter(|r| r.membership == Membership::Joined)
                .map(|_| ())
        })
        .await;
    }
    wait_for(&mut una_rooms, "everybody in the room", |rooms| {
        find(rooms, &room)
            .filter(|r| r.member_count == 4)
            .map(|_| ())
    })
    .await;

    let (to_una, mut una_heard) = common::collecting::<CallUpdate>();
    let unas = una.join_call(&room, to_una).await.unwrap();
    let joined = wait_for(&mut una_heard, "una joined, or told why not", |all| {
        all.iter().find_map(|u| match u {
            CallUpdate::Status {
                status: CallStatus::Joined,
            } => Some(true),
            CallUpdate::Ended { .. } => Some(false),
            _ => None,
        })
    })
    .await;
    if !joined {
        eprintln!("SKIPPED: this homeserver offers no calls");
        return;
    }
    let (to_vic, mut vic_heard) = common::collecting::<CallUpdate>();
    let vics = vic.join_call(&room, to_vic).await.unwrap();
    // Who has a hand up, by user, and the emoji shown now.
    let said = |all: &Vec<CallUpdate>| {
        let members = all.iter().rev().find_map(|u| match u {
            CallUpdate::Members { members, .. } => Some(members.clone()),
            _ => None,
        })?;
        let user = |id: &str| {
            members
                .iter()
                .find(|m| m.member_id == id)
                .map(|m| m.user_id.clone())
        };
        all.iter().rev().find_map(|u| match u {
            CallUpdate::Gestures { hands, emoji } => Some((
                hands.iter().filter_map(|id| user(id)).collect::<Vec<_>>(),
                emoji
                    .iter()
                    .filter_map(|e| Some((user(&e.member_id)?, e.emoji.clone())))
                    .collect::<Vec<_>>(),
            )),
            _ => None,
        })
    };
    let up = |whose: &str| {
        let whose = whose.to_owned();
        move |all: &Vec<CallUpdate>| {
            said(all)
                .filter(|(hands, _)| *hands == [whose.clone()])
                .map(|_| ())
        }
    };
    let none_up =
        |all: &Vec<CallUpdate>| said(all).filter(|(hands, _)| hands.is_empty()).map(|_| ());
    let shown = |whose: &str, emoji: &str| {
        let wanted = vec![(whose.to_owned(), emoji.to_owned())];
        move |all: &Vec<CallUpdate>| said(all).filter(|(_, emoji)| *emoji == wanted).map(|_| ())
    };
    let none_shown =
        |all: &Vec<CallUpdate>| said(all).filter(|(_, emoji)| emoji.is_empty()).map(|_| ());
    let count = |members: usize| {
        move |all: &Vec<CallUpdate>| {
            all.iter()
                .rev()
                .find_map(|u| match u {
                    CallUpdate::Members { members, .. } => Some(members.len()),
                    _ => None,
                })
                .filter(|now| *now == members)
                .map(|_| ())
        }
    };
    wait_for(&mut una_heard, "both in the call, at una", count(2)).await;
    wait_for(&mut vic_heard, "both in the call, at vic", count(2)).await;

    vics.set_hand(true).await.unwrap();
    wait_for(&mut vic_heard, "vic's hand, at vic", up(&ids[1])).await;
    wait_for(&mut una_heard, "vic's hand, at una", up(&ids[1])).await;
    // An emoji, for a moment; and nothing that is no emoji.
    assert!(unas.react("come here").await.is_err());
    unas.react("👍").await.unwrap();
    wait_for(&mut una_heard, "una's emoji, at una", shown(&ids[0], "👍")).await;
    wait_for(&mut vic_heard, "una's emoji, at vic", shown(&ids[0], "👍")).await;
    wait_for(&mut una_heard, "una's emoji gone, at una", none_shown).await;
    wait_for(&mut vic_heard, "una's emoji gone, at vic", none_shown).await;

    // Wim comes later: vic's hand is up for him too.
    let (to_wim, mut wim_heard) = common::collecting::<CallUpdate>();
    let wims = wim.join_call(&room, to_wim).await.unwrap();
    wait_for(&mut wim_heard, "vic's hand, at wim", up(&ids[1])).await;
    vics.set_hand(false).await.unwrap();
    for heard in [&mut una_heard, &mut vic_heard, &mut wim_heard] {
        wait_for(heard, "vic's hand lowered", none_up).await;
    }
    // Up again, and gone with vic, who lowers nothing. Come back, he has it down.
    vics.set_hand(true).await.unwrap();
    wait_for(&mut wim_heard, "vic's hand again, at wim", up(&ids[1])).await;
    wait_for(&mut una_heard, "vic's hand again, at una", up(&ids[1])).await;
    vics.leave();
    wait_for(&mut una_heard, "vic's hand gone with him, at una", none_up).await;
    wait_for(&mut wim_heard, "vic's hand gone with him, at wim", none_up).await;
    let (to_vic, mut vic_heard) = common::collecting::<CallUpdate>();
    let vics = vic.join_call(&room, to_vic).await.unwrap();
    wait_for(&mut una_heard, "vic back, at una", count(3)).await;
    wait_for(&mut vic_heard, "all three, at vic", count(3)).await;
    assert_eq!(
        said(&una_heard.borrow_and_update()).unwrap().0,
        Vec::<String>::new()
    );

    // Neither is something said in the conversation: of all this only what una writes now is
    // unread, and in the conversation.
    let (on_items, _) = channel::<Vec<TimelineItem>>();
    let at_una = una.open_timeline(&room, on_items).await.unwrap();
    at_una.send_text("said out loud").await.unwrap();
    let unread = wait_for(&mut xan_rooms, "what una wrote, unread", |rooms| {
        find(rooms, &room)
            .filter(|r| r.latest.as_ref().is_some_and(|l| l.text == "said out loud"))
            .map(|r| (r.unread_messages, r.unread_mentions))
    })
    .await;
    assert_eq!(unread, (1, 0));
    let (on_items, mut at_xan) = channel::<Vec<TimelineItem>>();
    let _reading = xan.open_timeline(&room, on_items).await.unwrap();
    let all = wait_for(&mut at_xan, "what una wrote", |items| {
        sent_message(items, "said out loud").map(|_| items.clone())
    })
    .await;
    let all = format!("{all:?}");
    assert!(!all.contains("👍") && !all.contains("🖐"), "{all}");
    drop((unas, vics, wims));
}

/// A call to one person goes to an encrypted conversation with just them: made only when asked
/// for, found again after that, and never one that a third was invited to or has joined, also
/// where it is still marked as the conversation with them. The room list offers it (or not) by
/// the same.
#[tokio::test(flavor = "multi_thread")]
async fn a_person_call_rechecks_invited_and_joined_members() {
    use smaltino_core::{CallUpdate, Error};
    let Some(lab) = lab_url() else { return };
    let dir = tempfile::tempdir().unwrap();
    let store = StoreConfig {
        base: dir.path().to_str().unwrap().to_owned(),
        key: None,
    };
    let run = common::run();
    let caller = format!("profileivy{run}");
    let friend = format!("profilejack{run}");
    let third = format!("profilekim{run}");
    let me = register(&lab, &caller, "ivy-secret-1").await;
    let peer = register(&lab, &friend, "jack-secret-1").await;
    let extra = register(&lab, &third, "kim-secret-1").await;
    let (ivy, _i, mut rooms) = syncing(&store, &lab, &caller, "ivy-secret-1").await;
    let (jack, _j, mut invites) = syncing(&store, &lab, &friend, "jack-secret-1").await;
    let (kim, _k, mut others) = syncing(&store, &lab, &third, "kim-secret-1").await;

    assert!(matches!(
        ivy.direct_call_room(me.as_str(), true).await,
        Err(Error::NotAPersonCall)
    ));
    let found = || async { ivy.direct_call_room(peer.as_str(), false).await.unwrap() };
    assert_eq!(found().await, None, "none is made unasked");
    let made = ivy.direct_call_room(peer.as_str(), true).await.unwrap();
    let room = made.expect("a conversation with Jack");
    wait_for(&mut invites, "only Jack invited", |list| {
        find(list, &room)
            .filter(|r| r.membership == Membership::Invited)
            .map(|_| ())
    })
    .await;
    wait_for(&mut rooms, "encrypted direct room", |list| {
        find(list, &room)
            .filter(|r| r.is_encrypted && r.call_partner.as_deref() == Some(peer.as_str()))
            .map(|_| ())
    })
    .await;
    assert_eq!(found().await.as_deref(), Some(room.as_str()));
    jack.join_room(&room).await.unwrap();
    wait_for(&mut rooms, "Jack joined", |list| {
        find(list, &room)
            .filter(|r| r.member_count == 2)
            .map(|_| ())
    })
    .await;
    assert_eq!(found().await.as_deref(), Some(room.as_str()));
    let listener = || common::collecting::<CallUpdate>().0;
    assert!(matches!(
        ivy.join_person_call(&room, extra.as_str(), false, listener())
            .await,
        Err(Error::NotAPersonCall)
    ));

    // The room changed while the user was answering the permission question.
    ivy.invite(&room, extra.as_str()).await.unwrap();
    wait_for(
        &mut rooms,
        "nobody to call where a third is invited",
        |list| {
            find(list, &room)
                .filter(|r| {
                    r.call_partner.is_none() && r.direct_with.as_deref() == Some(peer.as_str())
                })
                .map(|_| ())
        },
    )
    .await;
    wait_for(&mut others, "Kim invited", |list| {
        find(list, &room)
            .filter(|r| r.membership == Membership::Invited)
            .map(|_| ())
    })
    .await;
    assert!(matches!(
        ivy.join_person_call(&room, peer.as_str(), false, listener())
            .await,
        Err(Error::NotAPersonCall)
    ));
    assert_eq!(found().await, None, "a room with a third is not theirs");
    let made = ivy.direct_call_room(peer.as_str(), true).await.unwrap();
    let replacement = made.expect("a new conversation with Jack");
    assert_ne!(replacement, room);
    kim.join_room(&room).await.unwrap();
    wait_for(&mut rooms, "Kim joined the old room", |list| {
        find(list, &room)
            .filter(|r| r.member_count == 3)
            .map(|_| ())
    })
    .await;
    assert!(matches!(
        ivy.join_person_call(&room, peer.as_str(), false, listener())
            .await,
        Err(Error::NotAPersonCall)
    ));
    assert_eq!(found().await.as_deref(), Some(replacement.as_str()));
}

/// A call in a conversation of two is a phone call: answered, and hung up by the one who
/// called, it is over at the other end too, and nobody is rung again. An iPhone that
/// answered a ring from Element X stayed in the call alone and rang the caller back when they
/// hung up (build 1172, 2 December 2026); Element X ends it. In a larger room whoever stays
/// is left in the call, and so is one who joined a call in a room of two without a ring,
/// beside someone already in it.
#[tokio::test(flavor = "multi_thread")]
async fn a_call_of_two_ends_when_the_other_hangs_up_and_rings_nobody_back() {
    Box::pin(a_rung_call_of_two_ends_when_the_caller_hangs_up(true)).await;
}

/// The same in a room of two that is no conversation of two here (one made as a room, and
/// joined without the app's marking it): a call that rang there is a phone call all the
/// same, and is over at the end that answered once the one who called hangs up. An iPhone
/// joined to such a room stayed in the call alone, "Calling …", half a minute after the
/// one who called had hung up (a test on the phone, 3 December 2026).
#[tokio::test(flavor = "multi_thread")]
async fn a_rung_call_in_a_room_of_two_ends_when_the_caller_hangs_up() {
    Box::pin(a_rung_call_of_two_ends_when_the_caller_hangs_up(false)).await;
}

/// Xena calls Yuri in a room of two, `direct` a conversation of two at both ends or a plain
/// room; he answers, she hangs up: his call ends, and nobody is rung again.
#[allow(clippy::too_many_lines)] // one story, told in order
async fn a_rung_call_of_two_ends_when_the_caller_hangs_up(direct: bool) {
    use smaltino_core::{CallStatus, CallUpdate, Ring};
    let Some(lab) = lab_url() else { return };
    let dir = tempfile::tempdir().unwrap();
    let store = StoreConfig {
        base: dir.path().to_str().unwrap().to_owned(),
        key: None,
    };
    let run = common::run();
    // check-test-names: two tests come here, one with `direct` and one without.
    let (xena_name, yuri_name) = if direct {
        (format!("hangxena{run}"), format!("hangyuri{run}"))
    } else {
        (format!("roomxena{run}"), format!("roomyuri{run}"))
    };
    let xena_id = register(&lab, &xena_name, "xena-secret-1").await;
    let yuri_id = register(&lab, &yuri_name, "yuri-secret-1").await;
    let (xena, _xena_sub, _xena_rooms) = syncing(&store, &lab, &xena_name, "xena-secret-1").await;
    let (yuri, _yuri_sub, mut yuri_rooms) =
        syncing(&store, &lab, &yuri_name, "yuri-secret-1").await;
    // A conversation of two, as "Chat with someone" makes one; or a room with a name.
    let room = if direct {
        xena.start_direct_chat(yuri_id.as_str()).await.unwrap()
    } else {
        xena.create_room(Some("Kiln"), &[yuri_id.to_string()], true, None)
            .await
            .unwrap()
    };
    wait_for(&mut yuri_rooms, "the invitation, at yuri", |rooms| {
        find(rooms, &room)
            .filter(|r| r.membership == Membership::Invited)
            .map(|_| ())
    })
    .await;
    yuri.join_room(&room).await.unwrap();
    wait_for(&mut yuri_rooms, "the room at yuri, as asked", |rooms| {
        find(rooms, &room)
            .filter(|r| r.membership == Membership::Joined && r.is_direct == direct)
            .map(|_| ())
    })
    .await;
    let (to_rings, mut yuri_rings) = common::collecting::<Vec<Ring>>();
    let _yuri_ringing = yuri.subscribe_rings(to_rings);
    // What xena is rung for: nothing, all along.
    let (to_xena_rings, xena_rings) = common::collecting::<Vec<Ring>>();
    let _xena_ringing = xena.subscribe_rings(to_xena_rings);

    // Xena calls: yuri is rung.
    let (to_xena, mut xena_heard) = common::collecting::<CallUpdate>();
    let joined = if direct {
        xena.join_person_call(&room, yuri_id.as_str(), true, to_xena)
            .await
    } else {
        xena.join_call(&room, to_xena).await
    };
    let xenas = match joined {
        Ok(call) => call,
        // A homeserver without an SFU has no calls to join: nothing to test against it.
        Err(e) if e.to_string().contains("transport") || e.to_string().contains("SFU") => {
            eprintln!("SKIPPED: this homeserver offers no calls ({e})");
            return;
        }
        Err(e) => panic!("xena could not join the call: {e}"),
    };
    let joined = wait_for(&mut xena_heard, "xena joined, or told why not", |all| {
        all.iter().find_map(|u| match u {
            CallUpdate::Status {
                status: CallStatus::Joined,
            } => Some(true),
            // (A homeserver without an SFU, as the lab Synapse: the call ends at once.)
            CallUpdate::Ended { problem: Some(why) }
                if *why == smaltino_core::Error::NoCallServer.to_string() =>
            {
                Some(false)
            }
            _ => None,
        })
    })
    .await;
    if !joined {
        eprintln!("SKIPPED: this homeserver offers no calls");
        return;
    }
    let ring = wait_for(&mut yuri_rings, "the ring at yuri", |all| {
        all.last().and_then(|rings| rings.first().cloned())
    })
    .await;
    assert!(ring.rings, "a conversation of two is rung");
    assert_eq!(ring.video, direct, "as xena called: by video, or to talk");

    // Yuri answers, as the apps do: the ring goes, and he joins.
    yuri.dismiss_ring(&room);
    let (to_yuri, mut yuri_heard) = common::collecting::<CallUpdate>();
    let _yuris = yuri.join_call(&room, to_yuri).await.unwrap();
    let both = |all: &Vec<CallUpdate>| {
        all.iter()
            .rev()
            .find_map(|u| match u {
                CallUpdate::Members { members, .. } => Some(members.len() == 2),
                _ => None,
            })
            .filter(|both| *both)
            .map(|_| ())
    };
    wait_for(&mut yuri_heard, "both in the call, at yuri", both).await;
    wait_for(&mut xena_heard, "both in the call, at xena", both).await;
    // A while together: past the ten seconds that a call of vermiculatum's that would ring
    // waits for memberships that it cannot read yet.
    tokio::time::sleep(Duration::from_secs(12)).await;
    assert!(
        !yuri_heard
            .borrow()
            .iter()
            .any(|u| matches!(u, CallUpdate::Ended { .. })),
        "yuri's call ended while xena was in it: {:?}",
        yuri_heard.borrow()
    );

    // Xena hangs up: the call is over at yuri too, as left (no trouble to tell of).
    xenas.leave();
    let hung_up = std::time::Instant::now();
    let trouble = wait_for(&mut yuri_heard, "the end of the call, at yuri", |all| {
        all.iter().find_map(|u| match u {
            CallUpdate::Ended { problem } => Some(problem.clone()),
            _ => None,
        })
    })
    .await;
    assert_eq!(trouble, None, "yuri's call ended with trouble");
    println!(
        "NOTED: yuri's call ended {:.1} s after xena hung up",
        hung_up.elapsed().as_secs_f32()
    );
    // Until it ended, his call said that she had left it: not that nobody had come yet (the
    // phone said "Calling …" for two seconds, 4 December 2026).
    let last = yuri_heard
        .borrow()
        .iter()
        .rev()
        .find_map(|u| match u {
            CallUpdate::Members { members, left, .. } => Some((members.clone(), left.clone())),
            _ => None,
        })
        .expect("who is in the call, at yuri");
    assert!(
        last.0.iter().all(|m| m.user_id != xena_id.as_str()),
        "xena still in the call at its end, at yuri: {last:?}"
    );
    assert_eq!(
        last.1.map(|left| left.user_id),
        Some(xena_id.to_string()),
        "who left, at yuri"
    );
    wait_for(
        &mut yuri_rooms,
        "nobody in the call, in yuri's list",
        |rooms| {
            find(rooms, &room)
                .filter(|r| r.in_call.is_empty())
                .map(|_| ())
        },
    )
    .await;
    // And nobody was rung back.
    tokio::time::sleep(Duration::from_secs(5)).await;
    assert!(
        xena_rings.borrow().iter().all(Vec::is_empty),
        "xena was rung back: {:?}",
        xena_rings.borrow()
    );
    assert!(
        yuri_rings.borrow().last().is_some_and(Vec::is_empty),
        "a ring at yuri: {:?}",
        yuri_rings.borrow().last()
    );
}

/// A call whose memberships are sticky events (MSC4354), as the reference client sends
/// them, sends them encrypted in an encrypted room; smaltino's own calls keep theirs in
/// room state. Only the devices in the room when such a membership goes out get the key to
/// read it, so someone who joins the room after the call began could not see who is in it
/// until the next renewal, up to an hour on. The call sends its membership again when
/// someone joins it (vermiculatum since 9a44786): smaltino, joining the room and then the
/// call, sees the one who was there within seconds. From the room's screen, as the apps
/// join a call; and from the list, the room not open, as when a ring is answered.
///
/// Of a room that is not open the sync asks for the latest event alone, and the membership
/// sent again lands beside the ring that the one joining sends: the answer had the ring
/// only, and the membership was lost until the renewal (three runs in four, four of these
/// tests side by side, 2026-12-01). Now the room of a call this device is in comes in full
/// (`full_rooms.rs`).
///
/// The key comes on the sync's connection for encryption, the membership on the room
/// list's, and the membership can be first. vermiculatum before bc51585 heard it unreadable
/// then, and never again: four side by side, sixteen times each (2026-12-01), five failed
/// with the room open and six from the list. Since then it reads it when the key comes:
/// sixteen of sixteen each, the membership read within 0.8 s.
#[allow(clippy::too_many_lines)] // one story, told in order
async fn an_encrypted_sticky_membership_reaches_who_joins_after_it(open: bool) {
    use futures_util::StreamExt;
    use smaltino_core::CallUpdate;
    use vermiculatum::{Format, Slot, call::Event, upkeep::Status};
    let Some(lab) = lab_url() else { return };
    if !common::advertises(&lab, "org.matrix.msc4354").await {
        eprintln!("SKIPPED: this homeserver has no sticky events");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let store = StoreConfig {
        base: dir.path().to_str().unwrap().to_owned(),
        key: None,
    };
    let run = common::run();
    // (Both variants run side by side in one program, which has one `run`.)
    let variant = if open { "o" } else { "l" };
    let (xena_name, yuri_name) = (
        format!("stickyxena{variant}{run}"),
        format!("stickyyuri{variant}{run}"),
    );
    let xena_id = register(&lab, &xena_name, "xena-secret-1").await;
    let yuri_id = register(&lab, &yuri_name, "yuri-secret-1").await;
    let (xena, _xena_sub, _xena_rooms) = syncing(&store, &lab, &xena_name, "xena-secret-1").await;
    let room_id = xena
        .create_room(Some("Glaze"), &[yuri_id.to_string()], true, None)
        .await
        .unwrap();

    // Xena's call, in sticky events, while she is alone in the room.
    let room = xena
        .client()
        .get_room(<&matrix_sdk::ruma::RoomId>::try_from(room_id.as_str()).unwrap())
        .expect("the room, at xena");
    let mut config = vermiculatum_matrix_sdk::default_config(&room)
        .await
        .unwrap();
    assert!(config.keys.is_some(), "an encrypted room's call");
    config.membership = Format::Sticky;
    let mut xenas =
        match vermiculatum_matrix_sdk::join(&room, Slot::room_call(), Some(config)).await {
            Ok(call) => call,
            Err(e) => {
                eprintln!("SKIPPED: this homeserver offers no calls ({e})");
                return;
            }
        };
    // Her own membership, once it is out: the member that the call says is her.
    let own_event = tokio::time::timeout(TIMEOUT, async {
        let mut joined = false;
        while let Some(event) = xenas.events().next().await {
            match event {
                Event::Status(Status::Joined) => joined = true,
                Event::Status(Status::Failed(kind)) => panic!("xena's call failed: {kind:?}"),
                Event::Members(members) if joined => {
                    if let Some(own) = members.iter().find(|m| m.user_id == xena_id.as_str()) {
                        return own.event_id.clone();
                    }
                }
                _ => {}
            }
        }
        panic!("xena's call ended");
    })
    .await
    .expect("xena in her call, as she sees it");
    // At the server, the membership is encrypted.
    let sent: serde_json::Value = reqwest::Client::new()
        .get(format!(
            "{lab}/_matrix/client/v3/rooms/{room_id}/event/{own_event}"
        ))
        .bearer_auth(token(&xena))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(sent["type"], "m.room.encrypted", "{sent}");

    // Yuri signs in and joins the room only now: no device of his had the key to it.
    let (yuri, _yuri_sub, mut yuri_rooms) =
        syncing(&store, &lab, &yuri_name, "yuri-secret-1").await;
    yuri.join_room(&room_id).await.unwrap();
    wait_for(&mut yuri_rooms, "the room at yuri", |rooms| {
        find(rooms, &room_id)
            .filter(|r| r.membership == Membership::Joined)
            .map(|_| ())
    })
    .await;
    let (on_items, _yuri_items) = channel::<Vec<TimelineItem>>();
    let _yuri_timeline = if open {
        Some(yuri.open_timeline(&room_id, on_items).await.unwrap())
    } else {
        None
    };
    let started = std::time::Instant::now();
    let (to_yuri, mut yuri_heard) = common::collecting::<CallUpdate>();
    let yuris = yuri.join_call(&room_id, to_yuri).await.unwrap();
    // Within seconds he sees xena in the call: her membership went out again for him.
    let at_yuri = wait_for(&mut yuri_heard, "xena in the call, at yuri", |all| {
        all.iter()
            .rev()
            .find_map(|u| match u {
                CallUpdate::Members { members, .. } => Some(members.clone()),
                _ => None,
            })
            .filter(|members| members.iter().any(|m| m.user_id == xena_id.as_str()))
    })
    .await;
    eprintln!(
        "NOTED: {} ms from joining the call until xena's encrypted membership was read",
        started.elapsed().as_millis()
    );
    assert_eq!(at_yuri.len(), 2, "{at_yuri:?}");
    assert!(
        at_yuri
            .iter()
            .any(|m| m.own && m.user_id == yuri_id.as_str())
    );

    yuris.leave();
    drop(xenas);
}

#[tokio::test(flavor = "multi_thread")]
async fn an_encrypted_sticky_membership_reaches_who_joins_the_room_after_it() {
    Box::pin(an_encrypted_sticky_membership_reaches_who_joins_after_it(
        true,
    ))
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn an_encrypted_sticky_membership_reaches_who_joins_from_the_list() {
    Box::pin(an_encrypted_sticky_membership_reaches_who_joins_after_it(
        false,
    ))
    .await;
}

/// Parental control: switched on with a code, it lists only the rooms it allows and the
/// direct conversations with the people it allows; invitations and what is said elsewhere
/// are not announced; new conversations, joining, inviting and searching are refused. The
/// code opens it again, and it is kept across a new start of the app.
#[tokio::test(flavor = "multi_thread")]
#[allow(clippy::too_many_lines)]
async fn parental_control_shows_only_what_it_allows() {
    let Some(lab) = lab_url() else { return };
    let dir = tempfile::tempdir().unwrap();
    let store = StoreConfig {
        base: dir.path().to_str().unwrap().to_owned(),
        key: None,
    };
    let run = common::run();
    let (kid_name, pal_name, odd_name) = (
        format!("kid{run}"),
        format!("pal{run}"),
        format!("odd{run}"),
    );
    let kid_id = register(&lab, &kid_name, "kid-secret-1").await;
    let pal_id = register(&lab, &pal_name, "pal-secret-1").await;
    let odd_id = register(&lab, &odd_name, "odd-secret-1").await;
    let (kid, _kid_sub, mut kid_rooms) = syncing(&store, &lab, &kid_name, "kid-secret-1").await;
    let (pal, _pal_sub, _pal_rooms) = syncing(&store, &lab, &pal_name, "pal-secret-1").await;
    let (odd, _odd_sub, _odd_rooms) = syncing(&store, &lab, &odd_name, "odd-secret-1").await;

    // The kid is in a class room (to be allowed), a direct conversation with a friend (who
    // is to be allowed), and a room with someone else (not to be).
    let class = kid
        .create_room(Some("Class"), &[], false, None)
        .await
        .unwrap();
    let with_pal = kid.start_direct_chat(pal_id.as_str()).await.unwrap();
    let elsewhere = odd
        .create_room(Some("Elsewhere"), &[kid_id.to_string()], false, None)
        .await
        .unwrap();
    wait_for(&mut kid_rooms, "the invitation elsewhere", |rooms| {
        find(rooms, &elsewhere).map(|_| ())
    })
    .await;
    kid.join_room(&elsewhere).await.unwrap();
    pal.join_room(&with_pal).await.unwrap();
    wait_for(
        &mut kid_rooms,
        "all three rooms, the friend in theirs",
        |rooms| {
            (find(rooms, &class).is_some()
                && find(rooms, &with_pal).is_some_and(|r| r.member_count == 2)
                && find(rooms, &elsewhere).is_some())
            .then_some(())
        },
    )
    .await;
    let people: Vec<String> = kid
        .people_of_rooms()
        .await
        .unwrap()
        .into_iter()
        .map(|p| p.user_id)
        .collect();
    assert!(people.contains(&pal_id.to_string()), "{people:?}");

    // Not on before there is a code; a code is five digits.
    assert!(matches!(
        kid.set_parental(true, vec![class.clone()], vec![pal_id.to_string()])
            .await,
        Err(smaltino_core::Error::NoCode)
    ));
    assert!(matches!(
        kid.set_parental_code("1234").await,
        Err(smaltino_core::Error::CodeForm)
    ));
    kid.set_parental_code("24680").await.unwrap();
    let on = kid
        .set_parental(true, vec![class.clone()], vec![pal_id.to_string()])
        .await
        .unwrap();
    // Open while its settings are open; locked as they are left.
    assert!(on.enabled && !on.locked && on.has_code, "{on:?}");
    assert!(kid.lock_parental().locked);

    // Calling the friend goes on, in the conversation there is; not anyone else, nor in a new one.
    assert_eq!(
        kid.direct_call_room(pal_id.as_str(), true).await.unwrap(),
        Some(with_pal.clone())
    );
    assert!(matches!(
        kid.direct_call_room(odd_id.as_str(), true).await,
        Err(smaltino_core::Error::ParentalControl)
    ));
    assert!(matches!(
        kid.join_person_call(
            &elsewhere,
            odd_id.as_str(),
            false,
            common::collecting::<smaltino_core::CallUpdate>().0
        )
        .await,
        Err(smaltino_core::Error::ParentalControl)
    ));

    // Only the class and the conversation with the friend are listed.
    wait_for(&mut kid_rooms, "only what is allowed listed", |rooms| {
        (find(rooms, &class).is_some()
            && find(rooms, &with_pal).is_some()
            && find(rooms, &elsewhere).is_none())
        .then_some(())
    })
    .await;
    // What is said elsewhere is not announced, nor is an invitation; what the friend says is.
    let (on_announcement, mut news) = collecting::<Announcement>();
    let _news_sub = kid.subscribe_announcements(on_announcement);
    let odd_timeline = odd
        .open_timeline(&elsewhere, Box::new(|_: Vec<TimelineItem>| {}))
        .await
        .unwrap();
    odd_timeline
        .send_text("come and play elsewhere")
        .await
        .unwrap();
    let other = odd
        .create_room(Some("Other"), &[kid_id.to_string()], false, None)
        .await
        .unwrap();
    let pal_timeline = pal
        .open_timeline(&with_pal, Box::new(|_: Vec<TimelineItem>| {}))
        .await
        .unwrap();
    // (After the others, so that once it is there they would have been too.)
    tokio::time::sleep(Duration::from_secs(2)).await;
    pal_timeline.send_text("see you at school").await.unwrap();
    let first = wait_for(&mut news, "the friend's message announced", |news| {
        news.iter().find(|n| n.room_id == with_pal).cloned()
    })
    .await;
    assert_eq!(first.text, "see you at school");
    assert!(
        news.borrow().iter().all(|n| n.room_id == with_pal),
        "{:?}",
        news.borrow()
    );
    assert!(find(&kid_rooms.borrow(), &other).is_none());

    // What would reach anyone else is refused.
    for refused in [
        kid.create_room(Some("Mine"), &[], false, None)
            .await
            .map(|_| ()),
        kid.join_room(&other).await,
        kid.invite(&class, pal_id.as_str()).await,
        kid.search_all("play", &SearchFilter::default(), None)
            .await
            .map(|_| ()),
        kid.set_parental(false, vec![], vec![]).await.map(|_| ()),
        kid.set_parental_code("13579").await.map(|_| ()),
    ] {
        assert!(
            matches!(refused, Err(smaltino_core::Error::ParentalControl)),
            "{refused:?}"
        );
    }

    // The code opens it: everything is listed, the invitation too; locked, it holds again.
    assert!(matches!(
        kid.unlock_parental("11111"),
        Err(smaltino_core::Error::WrongCode)
    ));
    let open = kid.unlock_parental("24680").unwrap();
    assert!(open.enabled && !open.locked, "{open:?}");
    wait_for(&mut kid_rooms, "everything listed while open", |rooms| {
        (find(rooms, &elsewhere).is_some() && find(rooms, &other).is_some()).then_some(())
    })
    .await;
    kid.lock_parental();
    wait_for(
        &mut kid_rooms,
        "only what is allowed, locked again",
        |rooms| {
            (find(rooms, &elsewhere).is_none()
                && find(rooms, &other).is_none()
                && find(rooms, &class).is_some())
            .then_some(())
        },
    )
    .await;

    // Five wrong codes in a row: the next try waits, even with the right code.
    for _ in 0..5 {
        assert!(matches!(
            kid.unlock_parental("00000"),
            Err(smaltino_core::Error::WrongCode)
        ));
    }
    assert!(matches!(
        kid.unlock_parental("24680"),
        Err(smaltino_core::Error::TooManyTries(seconds)) if seconds > 0 && seconds <= 30
    ));

    // A new start of the app: it holds from the start, as it was left.
    let session = smaltino_core::Session::from_json(&kid.session().to_json()).unwrap();
    drop(odd_timeline);
    drop(pal_timeline);
    // (Put away, so that nothing of it writes to the store once the app restored on it has
    // loaded from there: one app on a store at a time, docs/ARCHITECTURE.md.)
    kid.put_away().await.unwrap();
    drop(kid);
    let kid = App::restore(session, None).await.unwrap();
    let again = kid.parental();
    assert!(again.enabled && again.locked && again.has_code, "{again:?}");
    assert_eq!(again.rooms, vec![class.clone()]);
    kid.start_sync().await;
    let (on_rooms, mut kid_rooms) = channel::<Vec<RoomSummary>>();
    let _kid_rooms = kid.subscribe_rooms(Box::new(move |list| on_rooms(list.rooms)));
    wait_for(
        &mut kid_rooms,
        "only what is allowed, after a new start",
        |rooms| {
            (find(rooms, &class).is_some()
                && find(rooms, &with_pal).is_some()
                && find(rooms, &elsewhere).is_none())
            .then_some(())
        },
    )
    .await;
}

/// The files of a room, as its info lists them: the pictures and
/// files sent into it, latest first, with who sent them; words are not among them. In an
/// unencrypted room the server picks them out; of an encrypted one this device does, from
/// what it decrypts. And a link to the room, to give to others.
#[tokio::test(flavor = "multi_thread")]
async fn a_rooms_files_are_listed_latest_first() {
    let Some(lab) = lab_url() else { return };
    let dir = tempfile::tempdir().unwrap();
    let store = StoreConfig {
        base: dir.path().to_str().unwrap().to_owned(),
        key: None,
    };
    let run = common::run();
    let name = format!("ida{run}");
    let ida_id = register(&lab, &name, "ida-secret-1").await;
    let (ida, _nel_sub, mut ida_rooms) = syncing(&store, &lab, &name, "ida-secret-1").await;

    for encrypted in [false, true] {
        let room = ida
            .create_room(Some("Slip recipes"), &[], encrypted, None)
            .await
            .unwrap();
        wait_for(&mut ida_rooms, "the new room", |list| {
            find(list, &room).map(|_| ())
        })
        .await;
        assert_eq!(
            ida.room_files(&room, None).await.unwrap().files,
            [],
            "files in a new room (encrypted: {encrypted})"
        );
        let link = ida.room_link(&room).await.unwrap();
        assert!(
            link.starts_with(&format!("https://matrix.to/#/{room}")),
            "{link}"
        );

        send_a_picture_words_and_a_sound(&ida, &room).await;
        // Synapse may leave a message just sent out of `/messages` for a moment, while
        // events of other rooms are still being written (seen beside other tests, 19
        // November): asked again until both files are there, for a few seconds.
        let mut found = ida.room_files(&room, None).await.unwrap();
        for _ in 0..50 {
            if found.files.len() >= 2 {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(100)).await;
            found = ida.room_files(&room, None).await.unwrap();
        }
        let listed: Vec<(&str, &str)> = found
            .files
            .iter()
            .map(|file| match &file.body {
                EventBody::Media { filename, .. } => {
                    (filename.as_str(), file.sender.user_id.as_str())
                }
                other => panic!("not a file: {other:?}"),
            })
            .collect();
        assert_eq!(
            listed,
            [("tone.ogg", ida_id.as_str()), ("slip.png", ida_id.as_str())],
            "encrypted: {encrypted}"
        );
        assert!(found.files[0].timestamp >= found.files[1].timestamp);
        // What was found can be fetched, decrypted where it was encrypted.
        let EventBody::Media { source, .. } = &found.files[1].body else {
            unreachable!()
        };
        assert_eq!(ida.media(source).await.unwrap(), PICTURE);
        // Asked further back, there is nothing older.
        if let Some(more) = found.more.as_deref() {
            assert_eq!(ida.room_files(&room, Some(more)).await.unwrap().files, []);
        }
    }
}

/// Sends a picture, some words and a sound into `room`, one after another, and waits until
/// the last of them is sent.
async fn send_a_picture_words_and_a_sound(app: &App, room: &str) {
    let (on_items, mut items) = channel::<Vec<TimelineItem>>();
    let timeline = app.open_timeline(room, on_items).await.unwrap();
    let file = |filename: &str, mime: &str, bytes: &[u8]| Attachment {
        filename: filename.to_owned(),
        mime: mime.to_owned(),
        bytes: bytes.to_vec(),
        width: None,
        height: None,
        duration: None,
        caption: None,
        thumbnail: None,
        voice: None,
    };
    timeline
        .send_file(file("slip.png", "image/png", PICTURE))
        .await
        .unwrap();
    timeline.send_text("kaolin, forty parts").await.unwrap();
    timeline
        .send_file(file("tone.ogg", "audio/ogg", TONE))
        .await
        .unwrap();
    wait_for(&mut items, "the sound sent", |items| {
        items
            .iter()
            .any(|item| {
                matches!(
                    item,
                    TimelineItem::Event {
                        event_id: Some(_),
                        body: EventBody::Media { filename, .. },
                        ..
                    } if filename == "tone.ogg"
                )
            })
            .then_some(())
    })
    .await;
}

/// The attach menu targets the chosen message even when it is below the thread root.
#[tokio::test(flavor = "multi_thread")]
async fn attachments_polls_and_places_reply_to_the_selected_message() {
    let Some(lab) = lab_url() else { return };
    let dir = tempfile::tempdir().unwrap();
    let store = StoreConfig {
        base: dir.path().to_str().unwrap().to_owned(),
        key: None,
    };
    let name = format!("replyfiles{}", common::run());
    register(&lab, &name, "reply-files-1").await;
    let (app, _rooms, _) = syncing(&store, &lab, &name, "reply-files-1").await;
    let room = app
        .create_room(Some("Reply attachments"), &[], false, None)
        .await
        .unwrap();
    let (on_items, mut items) = channel();
    let timeline = app.open_timeline(&room, on_items).await.unwrap();
    let question = "Which picture?";
    timeline.send_text(question).await.unwrap();
    let question_id = wait_for(&mut items, "the question", |items| {
        event_id_of(items, question)
    })
    .await;
    check_reply_attachments(&timeline, &mut items, question, &question_id, None).await;

    let (on_thread, mut thread_items) = channel();
    let thread = app
        .open_thread(&room, &question_id, on_thread)
        .await
        .unwrap();
    let followup = "And which detail?";
    thread.send_text(followup).await.unwrap();
    let target = wait_for(&mut thread_items, "the follow-up", |items| {
        event_id_of(items, followup)
    })
    .await;
    check_reply_attachments(
        &thread,
        &mut thread_items,
        followup,
        &target,
        Some(&question_id),
    )
    .await;
}

async fn check_reply_attachments(
    timeline: &TimelineHandle,
    items: &mut watch::Receiver<Vec<TimelineItem>>,
    question: &str,
    target: &str,
    thread: Option<&str>,
) {
    let to = wait_for(items, "a selectable reply target", |items| {
        sent_message(items, question)
    })
    .await;
    let file = Attachment {
        filename: "detail.png".into(),
        mime: "image/png".into(),
        bytes: PICTURE.to_vec(),
        width: None,
        height: None,
        duration: None,
        caption: Some("Here it is".into()),
        thumbnail: None,
        voice: None,
    };
    timeline.send_file_to(file, Some(&to)).await.unwrap();
    timeline
        .send_poll_to(
            "Which one?",
            &["Left".into(), "Right".into()],
            false,
            false,
            Some(&to),
        )
        .await
        .unwrap();
    timeline
        .send_location_to(52.0, 5.0, None, Some("Here".into()), false, Some(&to))
        .await
        .unwrap();

    for kind in ["picture", "poll", "location"] {
        let id = wait_for(items, kind, |items| {
            items.iter().find_map(|item| {
                let TimelineItem::Event {
                    id,
                    event_id: Some(_),
                    body,
                    ..
                } = item
                else {
                    return None;
                };
                let matches = match body {
                    EventBody::Media { filename, text, .. } => {
                        kind == "picture" && filename == "detail.png" && text == "Here it is"
                    }
                    EventBody::Poll { question, .. } => kind == "poll" && question == "Which one?",
                    EventBody::Location { description, .. } => {
                        kind == "location" && description.as_deref() == Some("Here")
                    }
                    _ => false,
                };
                matches.then(|| id.clone())
            })
        })
        .await;
        let source = timeline.event_source(&id).await.unwrap();
        let raw: serde_json::Value = serde_json::from_str(&source.original).unwrap();
        let relation = &raw["content"]["m.relates_to"];
        assert_eq!(
            relation["m.in_reply_to"]["event_id"], target,
            "{kind}: {relation}"
        );
        assert_eq!(
            relation["rel_type"].as_str(),
            thread.map(|_| "m.thread"),
            "{kind}"
        );
        assert_eq!(relation["event_id"].as_str(), thread, "{kind}");
        assert_ne!(relation["is_falling_back"], true, "{kind}");
    }
}

/// How long a process woken for one message is given here. A notification extension on
/// iOS has some twenty of its thirty seconds to spend; these tests share one process, in
/// which a call waits for the one before it, and a machine that may be busy.
const WOKEN_WITHIN: Duration = Duration::from_secs(60);

/// The key a reader's store is made with in the tests below, as the apps on a device make
/// theirs.
fn store_key() -> Vec<u8> {
    (0..32u8)
        .map(|n| n.wrapping_mul(29).wrapping_add(7))
        .collect()
}

/// The ID the server gave the message with this text.
fn event_id_of(items: &[TimelineItem], wanted: &str) -> Option<String> {
    items.iter().find_map(|item| match item {
        TimelineItem::Event {
            event_id: Some(id), ..
        } if text_of(item) == Some(wanted) => Some(id.clone()),
        _ => None,
    })
}

/// The one who writes in the tests of a device that is woken: in a room with the reader,
/// with the conversation open.
struct Writer {
    app: App,
    id: matrix_sdk::ruma::OwnedUserId,
    room: String,
    timeline: TimelineHandle,
    items: watch::Receiver<Vec<TimelineItem>>,
    _rooms: RoomListHandle,
}

impl Writer {
    /// Sends `text` and returns the ID the server gave the message: what a push would
    /// name.
    async fn send(&mut self, text: &str) -> String {
        self.timeline.send_text(text).await.unwrap();
        wait_for(&mut self.items, "the message on the server", |items| {
            event_id_of(items, text)
        })
        .await
    }

    /// As [`Writer::send`], with a key of its own: the message cannot be read with the key
    /// of the one before, and its key travels to the reader's device by itself.
    async fn send_with_a_new_key(&mut self, text: &str) -> String {
        let room_id = matrix_sdk::ruma::RoomId::parse(&self.room).unwrap();
        let room = self.app.client().get_room(&room_id).unwrap();
        room.discard_room_key().await.unwrap();
        self.send(text).await
    }
}

/// A writer and a reader, both signed in and syncing, in a room the writer made: the
/// reader has joined, and where the room is encrypted the writer can encrypt for the
/// reader's device.
async fn writer_and_reader(
    lab: &str,
    stores: (&StoreConfig, &StoreConfig),
    names: (&str, &str),
    room_name: &str,
    encrypted: bool,
) -> (
    Writer,
    App,
    RoomListHandle,
    watch::Receiver<Vec<RoomSummary>>,
) {
    Box::pin(writer_and_reader_at(
        lab, lab, stores, names, room_name, encrypted,
    ))
    .await
}

/// [`writer_and_reader`], with the reader signed in at `reader_at` (a lab proxy in front of
/// `lab`, say): the reader's device, and every process woken for it, asks there.
async fn writer_and_reader_at(
    lab: &str,
    reader_at: &str,
    stores: (&StoreConfig, &StoreConfig),
    names: (&str, &str),
    room_name: &str,
    encrypted: bool,
) -> (
    Writer,
    App,
    RoomListHandle,
    watch::Receiver<Vec<RoomSummary>>,
) {
    let run = common::run();
    let (writer_name, reader_name) = (format!("{}{run}", names.0), format!("{}{run}", names.1));
    let writer_id = register(lab, &writer_name, "writer-secret-1").await;
    let reader_id = register(lab, &reader_name, "reader-secret-1").await;
    let (writer, writer_sub, mut writer_rooms) =
        syncing(stores.0, lab, &writer_name, "writer-secret-1").await;
    let (reader, reader_sub, mut reader_rooms) =
        syncing(stores.1, reader_at, &reader_name, "reader-secret-1").await;
    let room = writer
        .create_room(Some(room_name), &[reader_id.to_string()], encrypted, None)
        .await
        .unwrap();
    wait_for(&mut reader_rooms, "the reader's invitation", |rooms| {
        find(rooms, &room).map(|_| ())
    })
    .await;
    reader.join_room(&room).await.unwrap();
    wait_for(&mut reader_rooms, "the reader in the room", |rooms| {
        find(rooms, &room)
            .filter(|r| r.membership == Membership::Joined && r.is_encrypted == encrypted)
            .map(|_| ())
    })
    .await;
    wait_for(&mut writer_rooms, "the writer to see the reader", |rooms| {
        find(rooms, &room)
            .filter(|r| r.member_count == 2)
            .map(|_| ())
    })
    .await;
    if encrypted {
        wait_until_reachable(lab, &reader).await;
        wait_until_known(&writer, &reader).await;
    }
    let (on_items, items) = channel::<Vec<TimelineItem>>();
    let timeline = writer.open_timeline(&room, on_items).await.unwrap();
    let writer = Writer {
        app: writer,
        id: writer_id,
        room,
        timeline,
        items,
        _rooms: writer_sub,
    };
    (writer, reader, reader_sub, reader_rooms)
}

/// Puts the app away as a device does: it no longer syncs and nothing of it is left,
/// only its store and what it kept to come back with, which is returned. A device does by
/// ending the process; here the app is put away first ([`App::put_away`]), so that nothing
/// of it writes to the store after an app restored on it has loaded from there (see
/// `an_app_put_away_writes_nothing_to_its_store_after`).
async fn put_away(app: App, rooms: RoomListHandle) -> Session {
    let session = app.session().clone();
    drop(rooms);
    app.put_away().await.unwrap();
    drop(app);
    session
}

/// How many events the store at `dir` holds of `room`, in its event cache: what is there
/// now, read apart from any app.
async fn events_in_store(dir: &str, room: &str) -> usize {
    use matrix_sdk_base::{
        event_cache::store::EventCacheStore as _,
        linked_chunk::{ChunkContent, LinkedChunkId},
    };
    let room = <&matrix_sdk::ruma::RoomId>::try_from(room).unwrap();
    let store = matrix_sdk::SqliteEventCacheStore::open(dir, None)
        .await
        .unwrap();
    let chunks = store
        .load_all_chunks(LinkedChunkId::Room(room))
        .await
        .unwrap();
    chunks
        .iter()
        .map(|chunk| match &chunk.content {
            ChunkContent::Items(events) => events.len(),
            ChunkContent::Gap(_) => 0,
        })
        .sum()
}

/// How many chunks the store at `dir` holds of `room` with no events in them, in its event
/// cache: what is there now, read apart from any app.
async fn empty_chunks_in_store(dir: &str, room: &str) -> usize {
    use matrix_sdk_base::{
        event_cache::store::EventCacheStore as _,
        linked_chunk::{ChunkContent, LinkedChunkId},
    };
    let room = <&matrix_sdk::ruma::RoomId>::try_from(room).unwrap();
    let store = matrix_sdk::SqliteEventCacheStore::open(dir, None)
        .await
        .unwrap();
    let chunks = store
        .load_all_chunks(LinkedChunkId::Room(room))
        .await
        .unwrap();
    chunks
        .iter()
        .filter(|chunk| matches!(&chunk.content, ChunkContent::Items(events) if events.is_empty()))
        .count()
}

/// Waits until `app` has filled the gap that the first limited answer of its sync left before
/// what is unread (`unread_gaps.rs`): its page back is written to the store by then. (One
/// still on its way when the app is put away is written by its event cache all the same, a
/// moment later, beside an app restored on the same store: see
/// `paging_back_after_restarts_goes_over_chunks_left_empty`.)
async fn gap_before_unread_filled(app: &App, what: &str) {
    let started = std::time::Instant::now();
    while app.gaps_filled().0 == 0 {
        assert!(started.elapsed() < TIMEOUT, "timed out waiting for {what}");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    eprintln!("{:>6} ms  {what}", started.elapsed().as_millis());
}

/// Asks what a process woken for this event would ask, and says how long the answer took.
async fn woken_for(
    session: &Session,
    key: Option<&[u8]>,
    room: &str,
    event_id: &str,
    what: &str,
) -> Woken {
    let started = std::time::Instant::now();
    let woken = announcement_for(session.clone(), key, room, event_id, WOKEN_WITHIN, None).await;
    let outcome = match &woken {
        Woken::Announce { .. } => "announced",
        Woken::Call { .. } => "a call",
        Woken::Nothing => "nothing to announce",
        Woken::Unknown => "unknown",
    };
    eprintln!(
        "{:>6} ms  woken for {what}: {outcome}",
        started.elapsed().as_millis()
    );
    woken
}

/// The announcement in `woken`, which has to be one.
fn announced_by(woken: Woken) -> (Announcement, bool) {
    match woken {
        Woken::Announce {
            announcement,
            noisy,
        } => (announcement, noisy),
        other => panic!("nothing was announced: {other:?}"),
    }
}

/// How many connections to the databases below `dir` this process has open, counted by
/// the write-ahead logs they hold: one each. (Not by the databases themselves. SQLite
/// keeps the file of a closed connection open for as long as another connection in the
/// process has the same database open, and here the app's have: an app that was put
/// away in a test is out of use, not out of memory.)
#[cfg(target_os = "linux")]
fn open_connections_below(dir: &str) -> usize {
    std::fs::read_dir("/proc/self/fd")
        .unwrap()
        .flatten()
        .filter_map(|fd| std::fs::read_link(fd.path()).ok())
        .filter(|target| target.starts_with(dir) && target.to_string_lossy().ends_with("-wal"))
        .count()
}

/// [`open_connections_below`], once the number has stood still for a second: an app that
/// was just put away may still be writing down what it heard last.
#[cfg(target_os = "linux")]
async fn settled_connections_below(dir: &str) -> usize {
    let mut open = open_connections_below(dir);
    let mut since = std::time::Instant::now();
    while since.elapsed() < Duration::from_secs(1) {
        tokio::time::sleep(Duration::from_millis(100)).await;
        let now = open_connections_below(dir);
        if now != open {
            (open, since) = (now, std::time::Instant::now());
        }
    }
    open
}

/// A device woken for a message that nobody encrypted, while its app is not running:
/// it says who wrote, where, and what, and whether with a sound. An invitation is
/// announced as one, until it has been taken.
#[tokio::test(flavor = "multi_thread")]
#[allow(clippy::too_many_lines)] // one story, told in order
async fn woken_for_a_plain_message() {
    // (What is asked can be handed to another thread, as the bindings will.)
    fn sendable<T: Send>(call: T) -> T {
        call
    }
    let Some(lab) = lab_url() else { return };
    let dir = tempfile::tempdir().unwrap();
    let store = StoreConfig {
        base: dir.path().to_str().unwrap().to_owned(),
        key: None,
    };
    let (mut writer, reader, reader_sub, _) = Box::pin(writer_and_reader(
        &lab,
        (&store, &store),
        ("wakenora", "wakeomar"),
        "Glaze notes",
        false,
    ))
    .await;
    let session = put_away(reader, reader_sub).await;

    let event_id = writer.send("the kiln is free at four").await;
    let woken = sendable(announcement_for(
        session.clone(),
        None,
        &writer.room,
        &event_id,
        WOKEN_WITHIN,
        None,
    ))
    .await;
    let (announcement, noisy) = announced_by(woken);
    assert_eq!(announcement.text, "the kiln is free at four");
    assert_eq!(announcement.room_id, writer.room);
    assert_eq!(announcement.room_name, "Glaze notes");
    assert_eq!(announcement.event_id.as_deref(), Some(event_id.as_str()));
    assert_eq!(announcement.sender.user_id, writer.id.as_str());
    assert!(
        !announcement.is_invitation && !announcement.is_mention,
        "{announcement:?}"
    );
    assert!(announcement.timestamp > 0);
    // Between two people a message comes with a sound, as the servers' rules have it.
    assert!(noisy, "{announcement:?}");

    // Asked again, the answer is the same: nothing was used up by asking.
    let again = woken_for(&session, None, &writer.room, &event_id, "the same message").await;
    assert_eq!(announced_by(again).0, announcement);

    // An invitation into a room the device has never heard of is announced as one, by
    // who sent it. Once the user has joined (here from elsewhere), it is no longer news.
    let invited_to = writer
        .app
        .create_room(
            Some("Raku day"),
            &[session.matrix.meta.user_id.to_string()],
            false,
            None,
        )
        .await
        .unwrap();
    let (on_items, mut items) = channel::<Vec<TimelineItem>>();
    let _timeline = writer
        .app
        .open_timeline(&invited_to, on_items)
        .await
        .unwrap();
    let invitation = wait_for(&mut items, "the invitation on the server", |items| {
        items.iter().find_map(|item| match item {
            TimelineItem::Event {
                event_id: Some(id),
                body:
                    EventBody::Membership {
                        user_id, change, ..
                    },
                ..
            } if *user_id == session.matrix.meta.user_id
                && change.as_deref() == Some("invited") =>
            {
                Some(id.clone())
            }
            _ => None,
        })
    })
    .await;
    let woken = woken_for(&session, None, &invited_to, &invitation, "an invitation").await;
    let (announcement, _) = announced_by(woken);
    assert!(announcement.is_invitation, "{announcement:?}");
    assert_eq!(announcement.room_id, invited_to);
    assert_eq!(announcement.room_name, "Raku day");
    assert_eq!(announcement.sender.user_id, writer.id.as_str());
    assert_eq!(announcement.event_id, None);
    assert_eq!(announcement.text, "");
    api_join(&lab, &session.matrix.tokens.access_token, &invited_to).await;
    // Taken at the server is not at once taken in what its sync says: Synapse still gave
    // the room as an invitation a moment after it had answered the join (in a full check,
    // 2026-11-22), and a device woken in that moment announces it, rightly. Asked again
    // until the server has caught up.
    let mut woken = Woken::Unknown;
    for _ in 0..40 {
        woken = woken_for(
            &session,
            None,
            &invited_to,
            &invitation,
            "an invitation taken",
        )
        .await;
        if woken == Woken::Nothing {
            break;
        }
        tokio::time::sleep(Duration::from_millis(250)).await;
    }
    assert_eq!(woken, Woken::Nothing);
}

/// The pictures of who wrote and of the room, for a device woken for a message while its
/// app is away, as iOS's extension asks for them once it knows what the message is: scaled
/// by the homeserver, in the order asked, none for a picture that is not there. Taken from
/// the app's cache where the app holds them at that size, and what is fetched is kept there:
/// a session whose token is refused still has both, at that size and no other.
#[tokio::test(flavor = "multi_thread")]
async fn woken_for_the_pictures_of_a_message() {
    let Some(lab) = lab_url() else { return };
    let dir = tempfile::tempdir().unwrap();
    // (With a key to the stores, as on iOS: the cache of pictures is opened with it too.)
    let key = vec![5u8; 32];
    let store = StoreConfig {
        base: dir.path().to_str().unwrap().to_owned(),
        key: Some(key.clone()),
    };
    let (mut writer, reader, reader_sub, mut reader_rooms) = Box::pin(writer_and_reader(
        &lab,
        (&store, &store),
        ("picnora", "picomar"),
        "Glaze notes",
        false,
    ))
    .await;
    let face = writer
        .app
        .set_avatar("image/png", PICTURE.to_vec())
        .await
        .unwrap();
    writer
        .app
        .set_room_picture(&writer.room, "image/png", PICTURE.to_vec())
        .await
        .unwrap();
    // (Until the room has a picture, a room of two may show the other's: Synapse puts
    // her new picture on her membership as well.)
    let room_picture = wait_for(&mut reader_rooms, "the room's picture", |rooms| {
        find(rooms, &writer.room)
            .and_then(|room| room.avatar_url.clone())
            .filter(|picture| *picture != face)
    })
    .await;
    // The app showed who wrote at the size the extension asks for, and so holds it.
    let size = 120;
    let shown = reader.avatar(&face, size).await.unwrap();
    let session = put_away(reader, reader_sub).await;

    let event_id = writer.send("the kiln is free at four").await;
    let (announcement, _) =
        announced_by(woken_for(&session, Some(&key), &writer.room, &event_id, "a message").await);
    assert_eq!(
        announcement.room_avatar.as_deref(),
        Some(room_picture.as_str())
    );

    let asked = [
        face.clone(),
        room_picture.clone(),
        format!(
            "mxc://{}/nothing-here",
            face.trim_start_matches("mxc://").split('/').next().unwrap()
        ),
    ];
    let pictures_of = |session: &Session, size: u32| {
        let session = session.clone();
        let (key, room, asked) = (key.clone(), writer.room.clone(), asked.clone());
        async move {
            let started = std::time::Instant::now();
            let pictures =
                pictures_for(session, Some(&key), &room, &asked, size, WOKEN_WITHIN).await;
            eprintln!(
                "{:>6} ms  pictures at {size}",
                started.elapsed().as_millis()
            );
            pictures
        }
    };
    let pictures = pictures_of(&session, size).await;
    assert_eq!(pictures.len(), 3);
    assert_eq!(
        pictures[0].as_deref(),
        Some(shown.as_slice()),
        "who wrote, as the app holds it"
    );
    let of_room = pictures[1].clone().expect("the room's picture");
    assert!(
        of_room.starts_with(b"\x89PNG") || of_room.starts_with(b"\xff\xd8"),
        "not a picture: {:?}",
        &of_room[..of_room.len().min(16)]
    );
    assert_eq!(pictures[2], None, "a picture that is not there");

    // With a token the server refuses: what the app held, and what was fetched above, are
    // there all the same, from the cache; at another size nothing is.
    let mut refused = session.clone();
    refused.matrix.tokens.access_token = "no-such-token".to_owned();
    let cached = pictures_of(&refused, size).await;
    assert_eq!(
        cached[0].as_deref(),
        Some(shown.as_slice()),
        "who wrote, from the cache"
    );
    assert_eq!(
        cached[1].as_deref(),
        Some(of_room.as_slice()),
        "the room's, kept when it was fetched"
    );
    assert_eq!(pictures_of(&refused, 64).await, vec![None, None, None]);

    // And the session itself still works: nothing was spoilt by asking.
    let woken = woken_for(
        &session,
        Some(&key),
        &writer.room,
        &event_id,
        "the same message",
    )
    .await;
    assert_eq!(announced_by(woken).0, announcement);
}

/// The ring in `woken`, which has to be a call; and whether it comes with a sound.
fn rung_by(woken: Woken) -> (smaltino_core::Ring, bool) {
    match woken {
        Woken::Call { ring, noisy } => (ring, noisy),
        other => panic!("no call: {other:?}"),
    }
}

/// The word that a call has started (MSC4075), as a call app sends it: `kind` "ring" or
/// "notification", for `mentions`, made at `sender_ts` and good for `lifetime` after.
fn word_of_a_call(
    kind: &str,
    mentions: &serde_json::Value,
    sender_ts: u64,
    lifetime: u64,
) -> serde_json::Value {
    serde_json::json!({
        "m.mentions": mentions, "notification_type": kind, "m.call.intent": "audio",
        "sender_ts": sender_ts, "lifetime": lifetime,
    })
}

/// A device woken for the word that someone started a call: a call, said by whom, where
/// and until when, not a message. In a plain room, where the server's rules and the
/// device's announce it as one for the whole room (the one who calls made the room, and may
/// notify all of it); and in an encrypted one, where the one who calls did not make the
/// room and may not, as anyone who calls the one who made a conversation: the server
/// announces it as something encrypted in a conversation of two, and the device, once it
/// has read it, finds no rule for it (`call_passed_over` in woken.rs). One that has run
/// out is still a call, which the device says was missed; one that tells of a call rather
/// than rings is said so; one for someone else is nothing.
#[tokio::test(flavor = "multi_thread")]
async fn woken_for_a_ring() {
    let Some(lab) = lab_url() else { return };
    let now = || {
        u64::try_from(
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_millis(),
        )
        .unwrap()
    };
    for (encrypted, names) in [
        (false, ("ringnora", "ringomar")),
        (true, ("ringpia", "ringquin")),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let store = StoreConfig {
            base: dir.path().to_str().unwrap().to_owned(),
            key: None,
        };
        let (writer, reader, reader_sub, _) = Box::pin(writer_and_reader(
            &lab,
            (&store, &store),
            names,
            "Wheel",
            encrypted,
        ))
        .await;
        let Writer {
            app: writer_app,
            id: writer_id,
            room: room_id,
            _rooms: writer_sub,
            ..
        } = writer;
        // Who calls, and the session of the device that is woken: in the plain room the
        // one who made it calls, in the encrypted one the other (who has to know the
        // woken device's keys first, to encrypt for it).
        let (caller, caller_id, _still_syncing, session) = if encrypted {
            // (A word of the reader's own has its device ask whose devices are in the room.)
            reader
                .client()
                .get_room(&matrix_sdk::ruma::RoomId::parse(&room_id).unwrap())
                .unwrap()
                .send_raw(
                    "m.room.message",
                    serde_json::json!({ "msgtype": "m.text", "body": "I am here too" }),
                )
                .await
                .unwrap();
            wait_until_known(&reader, &writer_app).await;
            let reader_id = UserId::parse(reader.user_id()).unwrap();
            let session = put_away(writer_app, writer_sub).await;
            (reader, reader_id, reader_sub, session)
        } else {
            let session = put_away(reader, reader_sub).await;
            (writer_app, writer_id, writer_sub, session)
        };
        let room = caller
            .client()
            .get_room(&matrix_sdk::ruma::RoomId::parse(&room_id).unwrap())
            .unwrap();
        let send = |content: serde_json::Value| {
            let room = room.clone();
            async move {
                room.send_raw("org.matrix.msc4075.rtc.notification", content)
                    .await
                    .unwrap()
                    .response
                    .event_id
                    .to_string()
            }
        };
        let what = if encrypted { "encrypted" } else { "plain" };
        let everyone = serde_json::json!({ "room": true });

        // A ring: by whom, where, and until when.
        let before = now();
        let event_id = send(word_of_a_call("ring", &everyone, before, 60_000)).await;
        let woken = woken_for(&session, None, &room_id, &event_id, what).await;
        let (ring, _) = rung_by(woken);
        assert!(ring.rings, "{ring:?}");
        assert_eq!(ring.room_id, room_id);
        assert_eq!(ring.room_name, "Wheel");
        assert_eq!(ring.event_id, event_id);
        assert_eq!(ring.caller.user_id, caller_id.as_str());
        assert!(
            ring.until >= before + 50_000 && ring.until <= now() + 60_000,
            "{ring:?}"
        );

        // A call the room is told of, which does not ring.
        let event_id = send(word_of_a_call("notification", &everyone, now(), 60_000)).await;
        let woken = woken_for(&session, None, &room_id, &event_id, what).await;
        assert!(!rung_by(woken).0.rings);

        // One whose time is over: still a call, until a time that is past.
        let long_ago = now() - 600_000;
        let event_id = send(word_of_a_call("ring", &everyone, long_ago, 30_000)).await;
        let woken = woken_for(&session, None, &room_id, &event_id, what).await;
        let (ring, _) = rung_by(woken);
        assert!(ring.rings && ring.until < now(), "{ring:?}");

        // One for someone else: nothing for this user.
        let others = serde_json::json!({ "user_ids": [caller_id.as_str()] });
        let event_id = send(word_of_a_call("ring", &others, now(), 60_000)).await;
        let woken = woken_for(&session, None, &room_id, &event_id, what).await;
        assert_eq!(woken, Woken::Nothing);
        drop(caller);
    }
}

/// A ring is said by itself: the word that rings for the user is not announced as a
/// message as well ("Call"), which stood beside "Missed call" once the ring was over (the
/// web and Android, 4 December 2026), where a device woken for it shows the ring alone
/// (`woken_for_a_ring`). A word that only tells of a call is announced as before, and so
/// is what is said after the ring.
#[tokio::test(flavor = "multi_thread")]
async fn a_ring_is_said_by_itself_not_announced_as_a_message() {
    let Some(lab) = lab_url() else { return };
    let now = || {
        u64::try_from(
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_millis(),
        )
        .unwrap()
    };
    let dir = tempfile::tempdir().unwrap();
    let store = StoreConfig {
        base: dir.path().to_str().unwrap().to_owned(),
        key: None,
    };
    let (mut writer, reader, _reader_sub, _) = Box::pin(writer_and_reader(
        &lab,
        (&store, &store),
        ("saidruth", "saidsven"),
        "Wheel",
        false,
    ))
    .await;
    let (on_announcement, mut news) = collecting::<Announcement>();
    let _news_sub = reader.subscribe_announcements(on_announcement);
    let (to_rings, mut rings) = collecting::<Vec<smaltino_core::Ring>>();
    let _ringing = reader.subscribe_rings(to_rings);
    let room = writer
        .app
        .client()
        .get_room(&matrix_sdk::ruma::RoomId::parse(&writer.room).unwrap())
        .unwrap();
    let send = |content: serde_json::Value| {
        let room = room.clone();
        async move {
            room.send_raw("org.matrix.msc4075.rtc.notification", content)
                .await
                .unwrap()
                .response
                .event_id
                .to_string()
        }
    };

    // The one who made the room rings the other, by name: it rings.
    let reader_alone = serde_json::json!({ "user_ids": [reader.user_id()] });
    let ring = send(word_of_a_call("ring", &reader_alone, now(), 60_000)).await;
    wait_for(&mut rings, "the ring", |all| {
        all.last()
            .filter(|on| on.iter().any(|one| one.event_id == ring && one.rings))
            .map(|_| ())
    })
    .await;
    // A call the room is told of, which does not ring: announced.
    let everyone = serde_json::json!({ "room": true });
    let told = send(word_of_a_call("notification", &everyone, now(), 60_000)).await;
    let announced = wait_for(&mut news, "the call the room is told of", |all| {
        all.iter()
            .find(|one| one.event_id.as_deref() == Some(told.as_str()))
            .cloned()
    })
    .await;
    assert_eq!(announced.text, "Call");
    // And a message after it: announced too, and the ring was not, before or after.
    let after = writer.send("on my way").await;
    wait_for(&mut news, "the message after the ring", |all| {
        all.iter()
            .any(|one| one.event_id.as_deref() == Some(after.as_str()))
            .then_some(())
    })
    .await;
    let said: Vec<_> = news
        .borrow()
        .iter()
        .map(|one| (one.event_id.clone(), one.text.clone()))
        .collect();
    assert!(
        said.iter()
            .all(|(id, _)| id.as_deref() != Some(ring.as_str())),
        "the ring announced as a message: {said:?}"
    );
}

/// A device woken for an encrypted message that its app had read before it was put
/// away: the key is on the device, and the answer is, word for word, what the app
/// itself announced. A store that is encrypted is opened with its key, and what a call
/// opened is closed again when it has answered.
#[tokio::test(flavor = "multi_thread")]
async fn woken_for_an_encrypted_message_the_app_had_read() {
    let Some(lab) = lab_url() else { return };
    let dir = tempfile::tempdir().unwrap();
    let store = StoreConfig {
        base: dir.path().join("writer").to_str().unwrap().to_owned(),
        key: None,
    };
    let key = store_key();
    let reader_store = StoreConfig {
        base: dir.path().join("reader").to_str().unwrap().to_owned(),
        key: Some(key.clone()),
    };
    let (mut writer, reader, reader_sub, _) = Box::pin(writer_and_reader(
        &lab,
        (&store, &reader_store),
        ("wakepim", "wakeqing"),
        "Wheel rota",
        true,
    ))
    .await;
    let (on_announcement, mut news) = collecting::<Announcement>();
    let news_sub = reader.subscribe_announcements(on_announcement);

    let event_id = writer.send("wedging at nine, bring an apron").await;
    let by_the_app = wait_for(&mut news, "the app's own announcement", |news| {
        news.iter()
            .find(|n| n.event_id.as_deref() == Some(event_id.as_str()))
            .cloned()
    })
    .await;
    assert_eq!(by_the_app.text, "wedging at nine, bring an apron");
    drop(news_sub);
    let session = put_away(reader, reader_sub).await;
    #[cfg(target_os = "linux")]
    let open_before = settled_connections_below(&reader_store.base).await;

    let woken = woken_for(
        &session,
        Some(&key),
        &writer.room,
        &event_id,
        "a message the app had read",
    )
    .await;
    assert_eq!(
        woken,
        Woken::Announce {
            announcement: by_the_app,
            noisy: true
        }
    );

    // With the wrong key, or none, the store does not open: nothing is known, and
    // nothing is harmed, as the right key shows after.
    let wrong: Vec<u8> = key.iter().map(|byte| byte ^ 0x5a).collect();
    for bad in [Some(wrong.as_slice()), None] {
        let woken = woken_for(
            &session,
            bad,
            &writer.room,
            &event_id,
            "a store it cannot open",
        )
        .await;
        assert_eq!(woken, Woken::Unknown);
    }
    let woken = woken_for(
        &session,
        Some(&key),
        &writer.room,
        &event_id,
        "the same message",
    )
    .await;
    assert_eq!(
        announced_by(woken).0.text,
        "wedging at nine, bring an apron"
    );

    // Each call opened the store, and none keeps it open: a process that is woken many
    // times in its life has little memory to live in.
    #[cfg(target_os = "linux")]
    {
        let started = std::time::Instant::now();
        while open_connections_below(&reader_store.base) > open_before {
            assert!(
                started.elapsed() < TIMEOUT,
                "{} connections to the reader's store are open, {open_before} before the calls",
                open_connections_below(&reader_store.base)
            );
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    }
}

/// A device woken for an encrypted message whose key it does not have: its app was put
/// away before the message was written, so the key waits on the server. The process that
/// is woken fetches the key itself. The app, back later, reads what was fetched without
/// it and what comes after, and what it writes is read: the two did not get in each
/// other's way.
#[tokio::test(flavor = "multi_thread")]
async fn woken_for_an_encrypted_message_it_has_no_key_for() {
    let Some(lab) = lab_url() else { return };
    let dir = tempfile::tempdir().unwrap();
    let store = StoreConfig {
        base: dir.path().join("writer").to_str().unwrap().to_owned(),
        key: None,
    };
    let key = store_key();
    let reader_store = StoreConfig {
        base: dir.path().join("reader").to_str().unwrap().to_owned(),
        key: Some(key.clone()),
    };
    let (mut writer, reader, reader_sub, _) = Box::pin(writer_and_reader(
        &lab,
        (&store, &reader_store),
        ("wakeravi", "wakesuus"),
        "Firing log",
        true,
    ))
    .await;
    let session = put_away(reader, reader_sub).await;
    let room = writer.room.clone();

    // The first message of the room: its key is made now, for a device that is not there.
    let first = writer.send("cone six, eight hours").await;
    let woken = woken_for(&session, Some(&key), &room, &first, "a key not here yet").await;
    let (announcement, _) = announced_by(woken);
    assert_eq!(announcement.text, "cone six, eight hours");
    assert_eq!(announcement.room_name, "Firing log");
    assert_eq!(announcement.sender.user_id, writer.id.as_str());

    // The next one is read with the key that was fetched; the one after has a key of
    // its own again.
    let second = writer.send("peep at the cones at five").await;
    let woken = woken_for(&session, Some(&key), &room, &second, "the key it fetched").await;
    assert_eq!(announced_by(woken).0.text, "peep at the cones at five");
    let third = writer.send_with_a_new_key("lid off tomorrow").await;
    let woken = woken_for(&session, Some(&key), &room, &third, "another new key").await;
    assert_eq!(announced_by(woken).0.text, "lid off tomorrow");

    // The app comes back to its store.
    let reader = App::restore(session, Some(&key)).await.unwrap();
    reader.start_sync().await;
    let (on_items, mut reader_items) = channel::<Vec<TimelineItem>>();
    let reader_timeline = reader.open_timeline(&room, on_items).await.unwrap();
    wait_for(&mut reader_items, "what was fetched without the app", |i| {
        has_text(i, "cone six, eight hours")?;
        has_text(i, "peep at the cones at five")?;
        has_text(i, "lid off tomorrow")
    })
    .await;
    writer
        .send_with_a_new_key("and the shelves need a wash")
        .await;
    wait_for(&mut reader_items, "a new message in the app", |i| {
        has_text(i, "and the shelves need a wash")
    })
    .await;
    reader_timeline
        .send_text("I will bring the wash")
        .await
        .unwrap();
    wait_for(
        &mut writer.items,
        "the reader's answer at the writer",
        |i| has_text(i, "I will bring the wash"),
    )
    .await;
}

/// The dangerous one: the app is running on its store, syncing, and a second process is
/// woken for message after message on the same store, each message with a key of its
/// own. Then the app stops syncing, as one in the background does, and the second process
/// fetches the keys itself. Then the app syncs again. Through all of it both go on
/// reading, and what the app writes is read: neither has broken the keys of the other.
#[tokio::test(flavor = "multi_thread")]
#[allow(clippy::too_many_lines)] // one story, told in order
async fn woken_beside_the_app_on_the_same_store() {
    /// How many messages each part of the story has.
    const EACH: usize = 6;
    let Some(lab) = lab_url() else { return };
    let dir = tempfile::tempdir().unwrap();
    let store = StoreConfig {
        base: dir.path().join("writer").to_str().unwrap().to_owned(),
        key: None,
    };
    let key = store_key();
    let reader_store = StoreConfig {
        base: dir.path().join("reader").to_str().unwrap().to_owned(),
        key: Some(key.clone()),
    };
    let (mut writer, reader, reader_sub, _) = Box::pin(writer_and_reader(
        &lab,
        (&store, &reader_store),
        ("waketine", "wakeuri"),
        "Slip trials",
        true,
    ))
    .await;
    let session = reader.session().clone();
    let room = writer.room.clone();
    let (on_items, mut reader_items) = channel::<Vec<TimelineItem>>();
    let reader_timeline = reader.open_timeline(&room, on_items).await.unwrap();

    // The app syncs, and the second process is woken the moment each message is on the
    // server: the two are after the same key at the same time. The app holds the lock on
    // the keys, so the second process leaves the key to it, and cannot always read the
    // message at once; asked again when the app has read it, it must.
    let mut late = 0;
    for n in 1..=EACH {
        let text = format!("trial {n}: beside the syncing app");
        let event_id = writer.send_with_a_new_key(&text).await;
        let woken = woken_for(&session, Some(&key), &room, &event_id, &text).await;
        if woken == Woken::Unknown {
            late += 1;
            wait_for(&mut reader_items, "the message in the app", |i| {
                has_text(i, &text)
            })
            .await;
            let again = woken_for(&session, Some(&key), &room, &event_id, &text).await;
            assert_eq!(announced_by(again).0.text, text);
        } else {
            assert_eq!(announced_by(woken).0.text, text);
        }
        wait_for(&mut reader_items, "the message in the app", |i| {
            has_text(i, &text)
        })
        .await;
    }
    if late > 0 {
        eprintln!(
            "NOTED: woken beside the syncing app, {late} of {EACH} messages could not be read at the first asking"
        );
    }

    // The app no longer syncs, but is still there with all it holds in memory. Now the
    // second process takes the lock and fetches each key itself.
    reader.stop_sync().await;
    let mut while_resting = Vec::new();
    for n in 1..=EACH {
        let text = format!("trial {n}: while the app rests");
        let event_id = writer.send_with_a_new_key(&text).await;
        let woken = woken_for(&session, Some(&key), &room, &event_id, &text).await;
        assert_eq!(announced_by(woken).0.text, text);
        while_resting.push(text);
    }

    // The app syncs again: it reads what was fetched without it, and what comes now;
    // and so does the second process, woken beside it once more. (Of what it missed, the
    // sync brings the last; the rest is asked for, as a view does.)
    reader.start_sync().await;
    let all_read = paginate_until(&reader_timeline, &reader_items, |items| {
        while_resting
            .iter()
            .all(|text| has_text(items, text).is_some())
    })
    .await;
    assert!(
        all_read,
        "the app does not read what came while it rested: {:#?}",
        *reader_items.borrow()
    );
    for n in 1..=EACH {
        let text = format!("trial {n}: the app syncs again");
        let event_id = writer.send_with_a_new_key(&text).await;
        wait_for(&mut reader_items, "a new message in the app", |i| {
            has_text(i, &text)
        })
        .await;
        let woken = woken_for(&session, Some(&key), &room, &event_id, &text).await;
        assert_eq!(announced_by(woken).0.text, text);
    }

    // What the app writes is read on the other side: its own keys still go out, over
    // the channel that both processes used.
    reader_timeline.send_text("all trials seen").await.unwrap();
    wait_for(&mut writer.items, "the reader's words at the writer", |i| {
        has_text(i, "all trials seen")
    })
    .await;
    // And once the app is put away, the second process still reads a new key's message.
    drop(reader_timeline);
    let session = put_away(reader, reader_sub).await;
    let event_id = writer
        .send_with_a_new_key("one more, the app is gone")
        .await;
    let woken = woken_for(&session, Some(&key), &room, &event_id, "one more").await;
    assert_eq!(announced_by(woken).0.text, "one more, the app is gone");
}

/// Nothing to announce: the user's own message, a message that was deleted, one in a
/// room they want to hear of only when they are named (and the one that names them is
/// announced, as a mention), one in a room or from a person that parental control does
/// not allow, one from someone they ignore.
#[tokio::test(flavor = "multi_thread")]
#[allow(clippy::too_many_lines)] // one story, told in order
async fn woken_for_what_is_not_to_be_announced() {
    let Some(lab) = lab_url() else { return };
    let dir = tempfile::tempdir().unwrap();
    let store = StoreConfig {
        base: dir.path().to_str().unwrap().to_owned(),
        key: None,
    };
    let (mut writer, reader, _reader_sub, _) = Box::pin(writer_and_reader(
        &lab,
        (&store, &store),
        ("wakevera", "wakewillem"),
        "Clay order",
        true,
    ))
    .await;
    let session = reader.session().clone();
    let (on_items, mut reader_items) = channel::<Vec<TimelineItem>>();
    let reader_timeline = reader.open_timeline(&writer.room, on_items).await.unwrap();
    let room = writer.room.clone();
    // The app is running here, and reads each message before the second process is asked:
    // what is tested is what is said of a message, not who fetches its key.
    let seen_by_the_app = reader_items.clone();
    let read_by_the_app = |text: &'static str| {
        let mut items = seen_by_the_app.clone();
        async move {
            wait_for(&mut items, "the message in the reader's app", |i| {
                has_text(i, text)
            })
            .await;
        }
    };

    // A message like any other is announced: the room is set up as it should be.
    let event_id = writer.send("ten kilos of porcelain?").await;
    read_by_the_app("ten kilos of porcelain?").await;
    let woken = woken_for(&session, None, &room, &event_id, "an ordinary message").await;
    assert_eq!(announced_by(woken).0.text, "ten kilos of porcelain?");

    // The user's own message, written on this device.
    reader_timeline.send_text("make it twenty").await.unwrap();
    let own = wait_for(&mut reader_items, "the reader's own message sent", |i| {
        event_id_of(i, "make it twenty")
    })
    .await;
    let woken = woken_for(&session, None, &room, &own, "the user's own message").await;
    assert_eq!(woken, Woken::Nothing);

    // A message that was deleted before the device was woken.
    let event_id = writer.send("no, forget the porcelain").await;
    let item = wait_for(&mut writer.items, "the message to delete", |i| {
        sent_message(i, "no, forget the porcelain")
    })
    .await;
    writer.timeline.delete(&item).await.unwrap();
    // Deleted at the writer's is not yet deleted on the server: their own app shows it
    // gone at once, before the server has heard. The device is woken once the deletion
    // has come down to the reader's app, which is when the server has it. (Woken before
    // that, the message is announced, and rightly: seen so on Synapse, on a busy machine.)
    for (items, what) in [
        (&mut writer.items, "the message deleted"),
        (&mut reader_items, "the message deleted, at the reader's"),
    ] {
        wait_for(items, what, |items| {
            items
                .iter()
                .any(|i| {
                    matches!(
                        i,
                        TimelineItem::Event {
                            event_id: Some(id),
                            body: EventBody::Redacted,
                            ..
                        } if *id == event_id
                    )
                })
                .then_some(())
        })
        .await;
    }
    let woken = woken_for(&session, None, &room, &event_id, "a deleted message").await;
    assert_eq!(woken, Woken::Nothing);

    // The room is set to tell of mentions only: a message that names nobody is not
    // announced, one that names the user is, and as a mention.
    reader
        .set_notifying(&room, Notifying::Mentions)
        .await
        .unwrap();
    let event_id = writer.send("stoneware it is").await;
    read_by_the_app("stoneware it is").await;
    let woken = woken_for(&session, None, &room, &event_id, "a room on mentions only").await;
    assert_eq!(woken, Woken::Nothing);
    writer
        .timeline
        .send_message(
            "@Willem can you fetch it?",
            &[Mention {
                user_id: reader.user_id().to_owned(),
                text: "@Willem".to_owned(),
            }],
        )
        .await
        .unwrap();
    let event_id = wait_for(&mut writer.items, "the mention on the server", |i| {
        event_id_of(i, "@Willem can you fetch it?")
    })
    .await;
    read_by_the_app("@Willem can you fetch it?").await;
    let woken = woken_for(&session, None, &room, &event_id, "a mention").await;
    let (announcement, _) = announced_by(woken);
    // (In the words the conversation shows: a mention is a name there, without the "@".)
    assert_eq!(announcement.text, "Willem can you fetch it?");
    assert!(announcement.is_mention, "{announcement:?}");
    reader.set_notifying(&room, Notifying::All).await.unwrap();

    // Parental control is switched on and allows another room, not this one. The app has
    // it open (whoever switched it on is still at its settings); the second process
    // cannot know that, and goes by what is kept: it holds. Allowing the room lets its
    // messages through again.
    let event_id = writer.send("the van comes friday").await;
    read_by_the_app("the van comes friday").await;
    // (And a conversation of the two of them alone, for what follows.)
    let direct = reader.start_direct_chat(writer.id.as_str()).await.unwrap();
    writer.app.join_room(&direct).await.unwrap();
    let (on_items, mut direct_items) = channel::<Vec<TimelineItem>>();
    let direct_timeline = writer.app.open_timeline(&direct, on_items).await.unwrap();
    let (on_items, mut direct_at_reader) = channel::<Vec<TimelineItem>>();
    let _direct_at_reader = reader.open_timeline(&direct, on_items).await.unwrap();
    direct_timeline
        .send_text("between us: it is a gift")
        .await
        .unwrap();
    let in_direct = wait_for(&mut direct_items, "the message on the server", |i| {
        event_id_of(i, "between us: it is a gift")
    })
    .await;
    wait_for(&mut direct_at_reader, "the message in the app", |i| {
        has_text(i, "between us: it is a gift")
    })
    .await;
    reader.set_parental_code("48213").await.unwrap();
    reader
        .set_parental(true, vec!["!another:room.example".to_owned()], Vec::new())
        .await
        .unwrap();
    let woken = woken_for(&session, None, &room, &event_id, "a room not allowed").await;
    assert_eq!(woken, Woken::Nothing);
    let woken = woken_for(&session, None, &direct, &in_direct, "a person not allowed").await;
    assert_eq!(woken, Woken::Nothing);
    reader
        .set_parental(true, vec![room.clone()], Vec::new())
        .await
        .unwrap();
    let woken = woken_for(&session, None, &room, &event_id, "a room that is allowed").await;
    assert_eq!(announced_by(woken).0.text, "the van comes friday");
    // Allowing a person allows the conversation of two with them, and nothing else
    // they are in.
    reader
        .set_parental(true, Vec::new(), vec![writer.id.to_string()])
        .await
        .unwrap();
    let woken = woken_for(
        &session,
        None,
        &direct,
        &in_direct,
        "a person who is allowed",
    )
    .await;
    assert_eq!(announced_by(woken).0.text, "between us: it is a gift");
    let woken = woken_for(&session, None, &room, &event_id, "their other room").await;
    assert_eq!(woken, Woken::Nothing);
    reader
        .set_parental(false, Vec::new(), Vec::new())
        .await
        .unwrap();

    // Someone the user ignores (last: the server holds back what they write from here).
    // What they wrote is never announced. Whether the answer is "nothing" or "unknown" is
    // the server's doing: one that hands the event over has the SDK refuse it for its
    // sender, one that keeps an ignored person's events from the user wherever they are
    // asked for leaves nothing to find. Both lab servers keep them (2026-11-21).
    reader.set_ignored(writer.id.as_str(), true).await.unwrap();
    let event_id = writer.send("are you still there?").await;
    let woken = woken_for(&session, None, &room, &event_id, "an ignored sender").await;
    assert!(
        matches!(woken, Woken::Nothing | Woken::Unknown),
        "{woken:?}"
    );
}

/// Unknown: an event that does not exist, a room the account is not in, a store that
/// is not there, words that are no IDs, no time to look, and a session the server no
/// longer knows. Each is answered, none panics, and none takes longer than it was given.
#[tokio::test(flavor = "multi_thread")]
async fn woken_for_what_cannot_be_known() {
    let Some(lab) = lab_url() else { return };
    let dir = tempfile::tempdir().unwrap();
    let store = StoreConfig {
        base: dir.path().join("stores").to_str().unwrap().to_owned(),
        key: None,
    };
    let (mut writer, reader, reader_sub, _) = Box::pin(writer_and_reader(
        &lab,
        (&store, &store),
        ("wakexander", "wakeyfke"),
        "Open studio",
        false,
    ))
    .await;
    let session = put_away(reader, reader_sub).await;
    let room = writer.room.clone();
    let event_id = writer.send("doors open at ten").await;

    // An event that does not exist.
    let nowhere = "$nosucheventwasever0000000000000000000000000";
    let woken = woken_for(&session, None, &room, nowhere, "an event that is not there").await;
    assert_eq!(woken, Woken::Unknown);

    // A room the account is not in, with a message that does exist.
    let elsewhere = writer
        .app
        .create_room(Some("Committee"), &[], false, None)
        .await
        .unwrap();
    let (on_items, mut items) = channel::<Vec<TimelineItem>>();
    let timeline = writer
        .app
        .open_timeline(&elsewhere, on_items)
        .await
        .unwrap();
    timeline.send_text("not for everyone").await.unwrap();
    let hidden = wait_for(&mut items, "the message on the server", |i| {
        event_id_of(i, "not for everyone")
    })
    .await;
    let woken = woken_for(&session, None, &elsewhere, &hidden, "a room it is not in").await;
    assert_eq!(woken, Woken::Unknown);

    // A store that is not there: nothing is made in its place.
    let gone = dir.path().join("moved-away");
    let lost = session.clone().below(gone.to_str().unwrap());
    let woken = woken_for(&lost, None, &room, &event_id, "a store that is not there").await;
    assert_eq!(woken, Woken::Unknown);
    assert!(!gone.exists(), "a store was made at {}", gone.display());

    // Words that are no IDs.
    for (bad_room, bad_event) in [("not a room", event_id.as_str()), (room.as_str(), "")] {
        let woken = woken_for(&session, None, bad_room, bad_event, "what is no ID").await;
        assert_eq!(woken, Woken::Unknown);
    }

    // No time to look: the answer is there as soon as the time is up.
    let started = std::time::Instant::now();
    let in_no_time = Duration::from_millis(1);
    let woken = announcement_for(session.clone(), None, &room, &event_id, in_no_time, None).await;
    assert_eq!(woken, Woken::Unknown);
    assert!(
        started.elapsed() < Duration::from_secs(2),
        "an answer due in a millisecond took {:?}",
        started.elapsed()
    );

    // A key for a store that was made without one.
    let key = store_key();
    let woken = woken_for(&session, Some(&key), &room, &event_id, "a key too many").await;
    assert_eq!(woken, Woken::Unknown);

    // After all that the message is still found.
    let woken = woken_for(&session, None, &room, &event_id, "a message that is there").await;
    assert_eq!(announced_by(woken).0.text, "doors open at ten");

    // The server no longer knows the session (signed out from elsewhere): no token is
    // renewed, nothing is found.
    let signed_out = reqwest::Client::new()
        .post(format!("{lab}/_matrix/client/v3/logout"))
        .bearer_auth(&session.matrix.tokens.access_token)
        .send()
        .await
        .expect("lab server reachable");
    assert!(signed_out.status().is_success(), "{}", signed_out.status());
    let woken = woken_for(&session, None, &room, &event_id, "a session that is gone").await;
    assert_eq!(woken, Woken::Unknown);
}

/// Every file below `dir` that this process has open. An app that is paused has none below
/// its store: no database, no write-ahead log, nothing a lock could be on.
#[cfg(target_os = "linux")]
fn open_files_below(dir: &str) -> Vec<String> {
    std::fs::read_dir("/proc/self/fd")
        .unwrap()
        .flatten()
        .filter_map(|fd| std::fs::read_link(fd.path()).ok())
        .filter(|target| target.starts_with(dir))
        .map(|target| target.to_string_lossy().into_owned())
        .collect()
}

/// How long a pause may take here when nothing is being sent: less than it waits for the
/// event cache at most, so that a pause which waited that out fails a test.
const PAUSED_WITHIN: Duration = Duration::from_millis(2500);

/// Sees that this process holds no file below `dir` open. Within a moment, that is: a
/// connection is closed by a thread of its own, which the SDK does not wait for, and the
/// pause gives it a tenth of a second. A machine that is busy may need longer, which is
/// said then.
#[cfg(target_os = "linux")]
async fn nothing_open_below(dir: &str) {
    let started = std::time::Instant::now();
    while !open_files_below(dir).is_empty() {
        assert!(
            started.elapsed() < Duration::from_secs(2),
            "still open: {:?}",
            open_files_below(dir)
        );
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    if started.elapsed() > Duration::from_millis(5) {
        eprintln!(
            "NOTED: files of the store were let go of only {} ms after the pause",
            started.elapsed().as_millis()
        );
    }
}
#[cfg(not(target_os = "linux"))]
async fn nothing_open_below(_dir: &str) {}

/// As [`nothing_open_below`], after a test has itself opened the store for a look: what
/// it opened is closed a moment later.
#[cfg(target_os = "linux")]
async fn closed_again_below(dir: &str) {
    let started = std::time::Instant::now();
    while !open_files_below(dir).is_empty() {
        assert!(
            started.elapsed() < TIMEOUT,
            "still open: {:?}",
            open_files_below(dir)
        );
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
}
#[cfg(not(target_os = "linux"))]
async fn closed_again_below(_dir: &str) {}

/// Whether nobody holds the lock on the keys in the store of `session`: taken here as a
/// second process takes it, by another name than the app's, and for no time at all. A
/// lock the app had not given back would keep this out until its lease ran out.
async fn the_lock_on_the_keys_is_free(session: &Session, key: Option<&[u8]>) -> bool {
    use matrix_sdk_crypto::store::CryptoStore;
    let config = matrix_sdk::SqliteStoreConfig::with_low_memory_config(&session.store).key(key);
    let keys = matrix_sdk::SqliteCryptoStore::open_with_config(&config)
        .await
        .unwrap();
    keys.try_take_leased_lock(0, "cross_process_lock", "a test")
        .await
        .unwrap()
        .is_some()
}

/// Pauses `app`, and sees that it is paused, soon, holds nothing of its store open, and
/// has given back its lock on the keys.
async fn pause(app: &App, store: &StoreConfig) {
    let started = std::time::Instant::now();
    app.pause().await.unwrap();
    let took = started.elapsed();
    eprintln!("{:>6} ms  paused", took.as_millis());
    assert!(app.is_paused());
    assert!(took < PAUSED_WITHIN, "the pause took {took:?}");
    nothing_open_below(&store.base).await;
    assert!(
        the_lock_on_the_keys_is_free(app.session(), store.key.as_deref()).await,
        "a paused app holds the lock on its keys"
    );
    closed_again_below(&store.base).await;
}

/// Resumes `app`, and says how long it took.
async fn resume(app: &App) {
    let started = std::time::Instant::now();
    app.resume().await.unwrap();
    eprintln!("{:>6} ms  resumed", started.elapsed().as_millis());
    assert!(!app.is_paused());
}

/// The texts in `items` that start with `start`, in the order they stand in.
fn texts_from(items: &[TimelineItem], start: &str) -> Vec<String> {
    items
        .iter()
        .filter_map(text_of)
        .filter(|text| text.starts_with(start))
        .map(str::to_owned)
        .collect()
}

/// An app that leaves the screen pauses: it stops syncing and closes its stores, every file
/// of them. What is written to it meanwhile waits on the server, also a message with a key
/// of its own; what its user writes meanwhile waits in the app. Resumed, the conversation
/// that was open goes on as it is: what came is there and readable, what was written goes
/// out, and both go on reading each other. Ended while paused, as iOS ends an app it has
/// suspended, it comes back from its store with all of it.
#[tokio::test(flavor = "multi_thread")]
#[allow(clippy::too_many_lines)] // one story, told in order
async fn a_paused_app_lets_go_of_its_stores_and_goes_on_after() {
    let Some(lab) = lab_url() else { return };
    let dir = tempfile::tempdir().unwrap();
    let store = StoreConfig {
        base: dir.path().join("writer").to_str().unwrap().to_owned(),
        key: None,
    };
    let key = store_key();
    let reader_store = StoreConfig {
        base: dir.path().join("reader").to_str().unwrap().to_owned(),
        key: Some(key.clone()),
    };
    let (mut writer, reader, reader_sub, mut reader_rooms) = Box::pin(writer_and_reader(
        &lab,
        (&store, &reader_store),
        ("pauseada", "pausebram"),
        "Kiln log",
        true,
    ))
    .await;
    let room = writer.room.clone();
    let (on_items, mut reader_items) = channel::<Vec<TimelineItem>>();
    let reader_timeline = std::sync::Arc::new(reader.open_timeline(&room, on_items).await.unwrap());
    writer.send("first, before the pause").await;
    wait_for(&mut reader_items, "a message before the pause", |i| {
        has_text(i, "first, before the pause")
    })
    .await;

    pause(&reader, &reader_store).await;
    writer.send("second, while it is paused").await;
    writer
        .send_with_a_new_key("third, with a key of its own")
        .await;
    // What the user does meanwhile waits for the resume: a message, a look further back.
    let sending = tokio::spawn({
        let timeline = reader_timeline.clone();
        async move { timeline.send_text("written while paused").await }
    });
    let older = tokio::spawn({
        let timeline = reader_timeline.clone();
        async move { timeline.paginate_backwards(20).await }
    });
    tokio::time::sleep(Duration::from_secs(1)).await;
    assert!(!sending.is_finished(), "a message was sent while paused");
    assert!(
        !older.is_finished(),
        "older messages were asked for while paused"
    );
    assert!(
        has_text(&reader_items.borrow(), "second, while it is paused").is_none(),
        "a paused app took in a message"
    );
    assert!(has_text(&writer.items.borrow(), "written while paused").is_none());
    // And nothing opened the store behind its back.
    nothing_open_below(&reader_store.base).await;

    resume(&reader).await;
    sending.await.unwrap().unwrap();
    older.await.unwrap().unwrap();
    // The conversation that was open all along, not one opened anew.
    wait_for(&mut reader_items, "what came while it was paused", |i| {
        has_text(i, "second, while it is paused")?;
        has_text(i, "third, with a key of its own")
    })
    .await;
    wait_for(&mut writer.items, "what was written while paused", |i| {
        has_text(i, "written while paused")
    })
    .await;
    wait_for(&mut reader_items, "its own message sent", |i| {
        is_sent(i, "written while paused")
    })
    .await;
    writer.send_with_a_new_key("fourth, after the resume").await;
    wait_for(&mut reader_items, "a message after the resume", |i| {
        has_text(i, "fourth, after the resume")
    })
    .await;
    reader_timeline
        .send_text("fifth, from the app")
        .await
        .unwrap();
    wait_for(&mut writer.items, "the app's words after the resume", |i| {
        has_text(i, "fifth, from the app")
    })
    .await;
    wait_for(&mut reader_rooms, "the list of rooms going on", |rooms| {
        find(rooms, &room)
            .filter(|r| {
                r.latest
                    .as_ref()
                    .is_some_and(|l| l.text == "fifth, from the app")
            })
            .map(|_| ())
    })
    .await;
    // (What the app wrote itself is not counted: the SDK now and then lists a sender's own
    // message twice for a while, pause or no pause. See `faults.rs`.)
    for text in [
        "first, before the pause",
        "second, while it is paused",
        "third, with a key of its own",
        "fourth, after the resume",
    ] {
        assert_eq!(texts_from(&reader_items.borrow(), text).len(), 1, "{text}");
    }

    // Ended while paused: started again from its store, it has it all and goes on.
    pause(&reader, &reader_store).await;
    writer.send_with_a_new_key("sixth, the app is gone").await;
    let session = reader.session().clone();
    drop(reader_timeline);
    drop(reader_sub);
    drop(reader);
    let reader = App::restore(session, Some(&key)).await.unwrap();
    reader.start_sync().await;
    let (on_items, reader_items) = channel::<Vec<TimelineItem>>();
    let reader_timeline = reader.open_timeline(&room, on_items).await.unwrap();
    // (A new start brings the last of a room; the rest is asked for, as a view does.)
    let all_there = paginate_until(&reader_timeline, &reader_items, |i| {
        [
            "first, before the pause",
            "third, with a key of its own",
            "written while paused",
            "sixth, the app is gone",
        ]
        .iter()
        .all(|text| has_text(i, text).is_some())
    })
    .await;
    assert!(
        all_there,
        "not all of it is there after a new start: {:#?}",
        *reader_items.borrow()
    );
    reader_timeline
        .send_text("seventh, back again")
        .await
        .unwrap();
    wait_for(
        &mut writer.items,
        "the app's words after a new start",
        |i| has_text(i, "seventh, back again"),
    )
    .await;
}

/// Pausing and resuming twice, at the same moment, from several sides and in any order: the
/// one asked for last is what holds, and the app goes on reading through all of it. Syncing
/// that is called off or asked for while paused is off or on after the resume.
#[tokio::test(flavor = "multi_thread")]
#[allow(clippy::too_many_lines)] // one story, told in order
async fn pausing_and_resuming_twice_and_out_of_order() {
    let Some(lab) = lab_url() else { return };
    let dir = tempfile::tempdir().unwrap();
    let store = StoreConfig {
        base: dir.path().join("writer").to_str().unwrap().to_owned(),
        key: None,
    };
    let reader_store = StoreConfig {
        base: dir.path().join("reader").to_str().unwrap().to_owned(),
        key: None,
    };
    let (mut writer, reader, _reader_sub, _) = Box::pin(writer_and_reader(
        &lab,
        (&store, &reader_store),
        ("pausecato", "pausedirk"),
        "Order book",
        false,
    ))
    .await;
    let room = writer.room.clone();
    let (on_items, mut reader_items) = channel::<Vec<TimelineItem>>();
    let reader_timeline = reader.open_timeline(&room, on_items).await.unwrap();

    // Resumed without a pause: nothing to do, and it goes on.
    resume(&reader).await;
    resume(&reader).await;
    writer.send("order 1").await;
    wait_for(&mut reader_items, "a message, never paused", |i| {
        has_text(i, "order 1")
    })
    .await;

    // Paused twice, resumed twice.
    pause(&reader, &reader_store).await;
    pause(&reader, &reader_store).await;
    writer.send("order 2").await;
    resume(&reader).await;
    resume(&reader).await;
    wait_for(&mut reader_items, "a message after two of each", |i| {
        has_text(i, "order 2")
    })
    .await;

    // Both at the same moment: the one asked for last holds. The pause is called off
    // before it has closed anything.
    let (paused, resumed) = tokio::join!(reader.pause(), reader.resume());
    paused.unwrap();
    resumed.unwrap();
    assert!(
        !reader.is_paused(),
        "a resume asked for after a pause holds"
    );
    writer.send("order 3").await;
    wait_for(
        &mut reader_items,
        "a message after a pause called off",
        |i| has_text(i, "order 3"),
    )
    .await;
    let (resumed, paused) = tokio::join!(reader.resume(), reader.pause());
    resumed.unwrap();
    paused.unwrap();
    assert!(reader.is_paused(), "a pause asked for after a resume holds");
    nothing_open_below(&reader_store.base).await;
    writer.send("order 4").await;

    // From several sides at once.
    let all = tokio::join!(reader.pause(), reader.pause(), reader.pause());
    assert!(all.0.is_ok() && all.1.is_ok() && all.2.is_ok(), "{all:?}");
    assert!(reader.is_paused());
    let both = tokio::join!(reader.resume(), reader.resume());
    assert!(both.0.is_ok() && both.1.is_ok(), "{both:?}");
    assert!(!reader.is_paused());
    wait_for(&mut reader_items, "a message after all at once", |i| {
        has_text(i, "order 4")
    })
    .await;

    // One after the other, with no time between.
    for round in 1..=6 {
        pause(&reader, &reader_store).await;
        writer.send(&format!("round {round}")).await;
        resume(&reader).await;
    }
    wait_for(&mut reader_items, "what came in six short pauses", |i| {
        (texts_from(i, "round ").len() == 6).then_some(())
    })
    .await;

    // Syncing called off while paused stays off after the resume; asked for while paused,
    // it starts with the resume.
    pause(&reader, &reader_store).await;
    reader.stop_sync().await;
    resume(&reader).await;
    writer.send("order 5").await;
    tokio::time::sleep(Duration::from_secs(2)).await;
    assert!(
        has_text(&reader_items.borrow(), "order 5").is_none(),
        "syncing went on, though it was called off"
    );
    pause(&reader, &reader_store).await;
    reader.start_sync().await;
    nothing_open_below(&reader_store.base).await;
    resume(&reader).await;
    wait_for(
        &mut reader_items,
        "a message once syncing was asked for",
        |i| has_text(i, "order 5"),
    )
    .await;

    // Every message once, in the order they were written; and the app still writes.
    let orders = texts_from(&reader_items.borrow(), "order ");
    assert_eq!(
        orders,
        ["order 1", "order 2", "order 3", "order 4", "order 5"]
    );
    assert!(
        each_once(&reader_items.borrow()),
        "{:#?}",
        *reader_items.borrow()
    );
    reader_timeline.send_text("all orders in").await.unwrap();
    wait_for(&mut writer.items, "the app's words at the writer", |i| {
        has_text(i, "all orders in")
    })
    .await;
}

/// Paused over and over while messages keep coming in, at whatever point of taking a sync
/// answer in the pause happens to fall: an answer on its way, one being read, one that the
/// event cache has not written down yet, the keys of the messages being taken in or tried
/// on them. Not one message is lost or unreadable, none is there twice, and they stand in
/// the order they were written. The last two of those points are hit on a busy machine
/// (`pause.rs`, 5): alone this passed all the same. Two copies of it at once on one core
/// that three endless loops keep busy (`taskset`) failed 6 of 40 runs without the waits for
/// keys, and none of 40 with them.
#[tokio::test(flavor = "multi_thread")]
async fn pausing_in_the_middle_of_syncing_loses_nothing() {
    const MESSAGES: usize = 24;
    let Some(lab) = lab_url() else { return };
    let dir = tempfile::tempdir().unwrap();
    let store = StoreConfig {
        base: dir.path().join("writer").to_str().unwrap().to_owned(),
        key: None,
    };
    let reader_store = StoreConfig {
        base: dir.path().join("reader").to_str().unwrap().to_owned(),
        key: Some(store_key()),
    };
    let (mut writer, reader, _reader_sub, _) = Box::pin(writer_and_reader(
        &lab,
        (&store, &reader_store),
        ("pauseedo", "pausefenna"),
        "Packing list",
        true,
    ))
    .await;
    let room = writer.room.clone();
    let (on_items, reader_items) = channel::<Vec<TimelineItem>>();
    let reader_timeline = reader.open_timeline(&room, on_items).await.unwrap();

    let writing = tokio::spawn(async move {
        for n in 1..=MESSAGES {
            writer.send(&format!("crate {n:02} is packed")).await;
            tokio::time::sleep(Duration::from_millis(150)).await;
        }
        writer
    });
    // (Times that differ from one round to the next, and are the same in every run.)
    let mut seed = 0x2545_f491_u32;
    let mut some_ms = |below: u32| {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        Duration::from_millis(u64::from((seed >> 8) % below))
    };
    let mut pauses = 0;
    while !writing.is_finished() {
        tokio::time::sleep(some_ms(250)).await;
        reader.pause().await.unwrap();
        pauses += 1;
        nothing_open_below(&reader_store.base).await;
        tokio::time::sleep(some_ms(120)).await;
        reader.resume().await.unwrap();
    }
    let mut writer = writing.await.unwrap();
    eprintln!("paused {pauses} times while {MESSAGES} messages came in");
    assert!(pauses >= 3, "only {pauses} pauses fell among the messages");

    // (More may have come in one pause than a sync answer brings: the rest is asked
    // for, as a view does.)
    let all_there = paginate_until(&reader_timeline, &reader_items, |items| {
        texts_from(items, "crate ").len() >= MESSAGES
    })
    .await;
    let crates = texts_from(&reader_items.borrow(), "crate ");
    // (A message that is there but cannot be read is lost all the same, and is said apart.)
    let unreadable = reader_items
        .borrow()
        .iter()
        .filter(|item| {
            matches!(
                item,
                TimelineItem::Event {
                    body: EventBody::UnableToDecrypt,
                    ..
                }
            )
        })
        .count();
    assert!(
        all_there,
        "messages were lost over the pauses, {unreadable} unreadable; there are {crates:#?}"
    );
    let wanted: Vec<String> = (1..=MESSAGES)
        .map(|n| format!("crate {n:02} is packed"))
        .collect();
    assert_eq!(crates, wanted);
    assert!(
        each_once(&reader_items.borrow()),
        "{:#?}",
        *reader_items.borrow()
    );
    reader_timeline
        .send_text("all crates counted")
        .await
        .unwrap();
    wait_for(&mut writer.items, "the app's words at the writer", |i| {
        has_text(i, "all crates counted")
    })
    .await;
}

/// What sync brought and the event cache never wrote down, because the stores closed in
/// between, is missed at the resume, and the sync begins anew: the app goes on, with all
/// that was said in it. The SDK cannot be made to lose an event there (the pause waits
/// for the cache, and no test got it to close too soon), so the app is told that one was
/// brought which the cache does not hold.
#[tokio::test(flavor = "multi_thread")]
async fn a_pause_between_the_sync_and_the_event_cache_begins_the_sync_anew() {
    let Some(lab) = lab_url() else { return };
    let dir = tempfile::tempdir().unwrap();
    let store = StoreConfig {
        base: dir.path().join("writer").to_str().unwrap().to_owned(),
        key: None,
    };
    let reader_store = StoreConfig {
        base: dir.path().join("reader").to_str().unwrap().to_owned(),
        key: Some(store_key()),
    };
    let (mut writer, reader, _reader_sub, _) = Box::pin(writer_and_reader(
        &lab,
        (&store, &reader_store),
        ("pauseilse", "pausejoris"),
        "Stock room",
        true,
    ))
    .await;
    let room = writer.room.clone();
    let (on_items, mut reader_items) = channel::<Vec<TimelineItem>>();
    let reader_timeline = reader.open_timeline(&room, on_items).await.unwrap();
    writer.send("ten bags of clay").await;
    wait_for(&mut reader_items, "a message before the pause", |i| {
        has_text(i, "ten bags of clay")
    })
    .await;

    // The pause waits for the cache to hold the event, as long as it waits for that at
    // most (three seconds), and closes the stores all the same.
    reader
        .pretend_sync_brought(&room, "$neverWrittenDown0000000000000000000000000000")
        .unwrap();
    let started = std::time::Instant::now();
    reader.pause().await.unwrap();
    let took = started.elapsed();
    eprintln!(
        "{:>6} ms  paused, after waiting for the event cache",
        took.as_millis()
    );
    assert!(reader.is_paused());
    assert!(
        took >= Duration::from_secs(3),
        "the pause did not wait for the event cache: {took:?}"
    );
    nothing_open_below(&reader_store.base).await;
    writer.send("two bags of grog").await;
    writer.send_with_a_new_key("and a bucket of slip").await;

    // The resume misses the event, and has the sync begin anew, once.
    assert_eq!(reader.syncs_begun_anew(), 0);
    resume(&reader).await;
    assert_eq!(reader.syncs_begun_anew(), 1);
    let said = [
        "ten bags of clay",
        "two bags of grog",
        "and a bucket of slip",
    ];
    let all_there = paginate_until(&reader_timeline, &reader_items, |items| {
        said.iter().all(|text| has_text(items, text).is_some())
    })
    .await;
    assert!(
        all_there,
        "the app does not have what was said: {:#?}",
        *reader_items.borrow()
    );

    // It goes on from there as ever: a pause with nothing missing, and both read on.
    pause(&reader, &reader_store).await;
    writer.send("that is the order").await;
    resume(&reader).await;
    assert_eq!(reader.syncs_begun_anew(), 1);
    wait_for(&mut reader_items, "a message after the second pause", |i| {
        has_text(i, "that is the order")
    })
    .await;
    reader_timeline.send_text("it is on its way").await.unwrap();
    wait_for(&mut writer.items, "the app's words at the writer", |i| {
        has_text(i, "it is on its way")
    })
    .await;
    for text in said {
        assert_eq!(texts_from(&reader_items.borrow(), text).len(), 1, "{text}");
    }
}

/// What the pause is for: while the app is paused, a second process, woken for a message,
/// takes the locks on the app's stores and reads the message there, fetching its key
/// itself; then the app resumes on the same stores and reads what the other fetched, what
/// comes after, and is read. Also with the two at the same moment: woken while the app is
/// resuming, and while it is pausing.
#[tokio::test(flavor = "multi_thread")]
#[allow(clippy::too_many_lines)] // one story, told in order
async fn woken_while_the_app_is_paused() {
    /// How many messages each part of the story has.
    const EACH: usize = 4;
    let Some(lab) = lab_url() else { return };
    let dir = tempfile::tempdir().unwrap();
    let store = StoreConfig {
        base: dir.path().join("writer").to_str().unwrap().to_owned(),
        key: None,
    };
    let key = store_key();
    let reader_store = StoreConfig {
        base: dir.path().join("reader").to_str().unwrap().to_owned(),
        key: Some(key.clone()),
    };
    let (mut writer, reader, _reader_sub, _) = Box::pin(writer_and_reader(
        &lab,
        (&store, &reader_store),
        ("pausegijs", "pausehanna"),
        "Night shift",
        true,
    ))
    .await;
    let session = reader.session().clone();
    let room = writer.room.clone();
    let (on_items, mut reader_items) = channel::<Vec<TimelineItem>>();
    let reader_timeline = reader.open_timeline(&room, on_items).await.unwrap();
    writer.send("the day shift has left").await;
    wait_for(&mut reader_items, "a message before the pause", |i| {
        has_text(i, "the day shift has left")
    })
    .await;

    // The app is paused: it holds no file of its store and no lock in it. The second
    // process is woken for each message as it is written, each with a key of its own
    // that waits on the server: it takes the locks, fetches the key and reads the message,
    // at the first asking, and lets go again.
    pause(&reader, &reader_store).await;
    let mut while_paused = Vec::new();
    for n in 1..=EACH {
        let text = format!("round {n}: the app is paused");
        let event_id = writer.send_with_a_new_key(&text).await;
        let woken = woken_for(&session, Some(&key), &room, &event_id, &text).await;
        assert_eq!(announced_by(woken).0.text, text);
        while_paused.push(text);
    }
    // (Nor does the second process keep anything open once it has answered.)
    closed_again_below(&reader_store.base).await;
    assert!(
        has_text(&reader_items.borrow(), "round 1: the app is paused").is_none(),
        "a paused app took in a message"
    );

    // The app resumes on what the other left: it reads the messages whose keys were
    // fetched without it, and a new one; and what it writes is read.
    resume(&reader).await;
    let all_read = paginate_until(&reader_timeline, &reader_items, |items| {
        while_paused
            .iter()
            .all(|text| has_text(items, text).is_some())
    })
    .await;
    assert!(
        all_read,
        "the app does not read what came while it was paused: {:#?}",
        *reader_items.borrow()
    );
    writer
        .send_with_a_new_key("the app is back, and reads this")
        .await;
    wait_for(&mut reader_items, "a new message in the app", |i| {
        has_text(i, "the app is back, and reads this")
    })
    .await;
    reader_timeline
        .send_text("back, and writing")
        .await
        .unwrap();
    wait_for(&mut writer.items, "the app's words at the writer", |i| {
        has_text(i, "back, and writing")
    })
    .await;

    // The two at the same moment. Woken while the app resumes: whichever has the lock on
    // the keys first, the message is read by both in the end.
    for n in 1..=EACH {
        pause(&reader, &reader_store).await;
        let text = format!("round {n}: woken as the app resumes");
        let event_id = writer.send_with_a_new_key(&text).await;
        let (woken, resumed) = tokio::join!(
            woken_for(&session, Some(&key), &room, &event_id, &text),
            reader.resume()
        );
        resumed.unwrap();
        wait_for(&mut reader_items, "the message in the app", |i| {
            has_text(i, &text)
        })
        .await;
        // (Beside an app that syncs, the key may be the app's to fetch: asked again once
        // the app has read the message, the answer is there. See the test above this.)
        let woken = match woken {
            Woken::Unknown => woken_for(&session, Some(&key), &room, &event_id, &text).await,
            known => known,
        };
        assert_eq!(announced_by(woken).0.text, text);
    }
    // Woken while the app pauses: the message is read there, or once the app has let go.
    for n in 1..=EACH {
        let text = format!("round {n}: woken as the app pauses");
        let event_id = writer.send_with_a_new_key(&text).await;
        let (woken, paused) = tokio::join!(
            woken_for(&session, Some(&key), &room, &event_id, &text),
            reader.pause()
        );
        paused.unwrap();
        let woken = match woken {
            Woken::Unknown => woken_for(&session, Some(&key), &room, &event_id, &text).await,
            known => known,
        };
        assert_eq!(announced_by(woken).0.text, text);
        resume(&reader).await;
        let read = paginate_until(&reader_timeline, &reader_items, |items| {
            has_text(items, &text).is_some()
        })
        .await;
        assert!(read, "the app does not read {text:?}");
    }

    // After all of it both still read each other, each message once.
    writer.send_with_a_new_key("the night shift is in").await;
    wait_for(&mut reader_items, "a last message in the app", |i| {
        has_text(i, "the night shift is in")
    })
    .await;
    reader_timeline.send_text("and awake").await.unwrap();
    wait_for(
        &mut writer.items,
        "the app's last words at the writer",
        |i| has_text(i, "and awake"),
    )
    .await;
    // (Of what the writer wrote; what the app wrote itself is not counted, as above.)
    let rounds = texts_from(&reader_items.borrow(), "round ");
    let mut each = rounds.clone();
    each.sort();
    each.dedup();
    assert_eq!(
        rounds.len(),
        each.len(),
        "a message is there twice: {rounds:#?}"
    );
}

/// The connection a sliding sync request is on (its `conn_id`), from its body, which the
/// proxy's log gives where the query asks for bodies.
fn conn_of(sync: &Passed) -> String {
    sync.body
        .as_deref()
        .and_then(|body| serde_json::from_str::<serde_json::Value>(body).ok())
        .and_then(|body| body["conn_id"].as_str().map(str::to_owned))
        .unwrap_or_default()
}

/// The position a sliding sync request goes on from (in the body in the accepted form, in
/// the query in the older one); none where it begins its connection anew.
fn pos_of(sync: &Passed) -> Option<String> {
    let in_query = sync
        .path
        .split(['?', '&'])
        .find_map(|part| part.strip_prefix("pos="))
        .map(str::to_owned);
    in_query.or_else(|| {
        sync.body
            .as_deref()
            .and_then(|body| serde_json::from_str::<serde_json::Value>(body).ok())
            .and_then(|body| body["pos"].as_str().map(str::to_owned))
    })
}

/// Whether a sliding sync request goes on from a position ([`pos_of`]).
fn goes_on(sync: &Passed) -> bool {
    pos_of(sync).is_some()
}

/// What the proxy saw of the sync connections of `token` after its entry `since`: per
/// connection, how many requests began it anew and how many the server answered with
/// `M_UNKNOWN_POS`; printed under `what`, and the refused ones returned.
async fn connections_since(proxy: &Proxy, token: &str, since: u64, what: &str) -> Vec<String> {
    let syncs = proxy
        .log(&serde_json::json!({
            "path": ANY_SYNC, "token": token, "since": since, "bodies": true,
        }))
        .await;
    let refused = proxy
        .log(&serde_json::json!({
            "path": ANY_SYNC, "token": token, "since": since, "bodies": true,
            "response": "M_UNKNOWN_POS",
        }))
        .await;
    let mut conns: Vec<String> = syncs.iter().map(conn_of).collect();
    conns.sort();
    conns.dedup();
    let mut said = Vec::new();
    for conn in conns {
        let of = |p: &&Passed| conn_of(p) == conn;
        let asked = syncs.iter().filter(of).count();
        let anew = syncs.iter().filter(of).filter(|p| !goes_on(p)).count();
        let unknown = refused.iter().filter(of).count();
        // How long its requests took: the sync for keys holds the lock on the key store for
        // as long (`EncryptionSyncService::next_sync_with_lock`).
        let mut took: Vec<u64> = syncs.iter().filter(of).filter_map(|p| p.ms).collect();
        took.sort_unstable();
        let took = match (took.get(took.len() / 2), took.last()) {
            (Some(middle), Some(most)) => format!(", {middle} ms in the middle, {most} at most"),
            _ => String::new(),
        };
        said.push(format!(
            "{conn}: {asked} asked, {anew} begun anew, {unknown} M_UNKNOWN_POS{took}"
        ));
    }
    eprintln!("connections, {what}: {}", said.join("; "));
    refused
        .iter()
        .map(|p| {
            format!(
                "{what}: {} (request {}, {})",
                conn_of(p),
                p.id,
                if goes_on(p) {
                    "with a pos"
                } else {
                    "without one"
                }
            )
        })
        .collect()
}

/// One device's ordinary life never has the server forget where one of its sync connections
/// stood (`M_UNKNOWN_POS`): its app syncs, rests and syncs again (as Android's does out of
/// sight), a process woken for a push reads messages beside it and while it is paused (iOS's
/// extension), and it pauses and resumes. The process woken for a message whose key is not
/// on the device yet fetches the key with a sync for keys of its own, on the connection the
/// app's sync for keys uses (`encryption`, the SDK's one name for it): begun anew there, the
/// server forgot the app's position, and the app's next request after the resume was refused
/// ("the connection was started over"; a production server counted some hundred such an
/// hour from the apps from 21 December 2026). Synapse takes that position, and is seen to by
/// what the app sends. Counted through the lab proxy, for the reader's token: the app's
/// requests and those of every process woken for it.
#[tokio::test(flavor = "multi_thread")]
#[allow(clippy::too_many_lines)] // one story, told in order
async fn a_devices_life_never_loses_its_sync_positions() {
    /// How many messages each part of the story has.
    const EACH: usize = 3;
    let Some(lab) = lab_url() else { return };
    let proxy = Proxy::start(&lab);
    let dir = tempfile::tempdir().unwrap();
    let store = StoreConfig {
        base: dir.path().join("writer").to_str().unwrap().to_owned(),
        key: None,
    };
    let key = store_key();
    let reader_store = StoreConfig {
        base: dir.path().join("reader").to_str().unwrap().to_owned(),
        key: Some(key.clone()),
    };
    let (mut writer, reader, _reader_sub, _) = Box::pin(writer_and_reader_at(
        &lab,
        proxy.url(),
        (&store, &reader_store),
        ("lifewim", "lifexan"),
        "Kiln log",
        true,
    ))
    .await;
    let session = reader.session().clone();
    let reader_token = token(&reader);
    let room = writer.room.clone();
    let (on_items, mut reader_items) = channel::<Vec<TimelineItem>>();
    let reader_timeline = reader.open_timeline(&room, on_items).await.unwrap();
    let mut refused = Vec::new();
    // Each part ends once the app has asked again on both its connections (a refusal of a
    // position the part made unknown comes with that), and says what the proxy saw.
    let settled = async |since: u64, what: &str, refused: &mut Vec<String>| {
        for conn in ["room-list", "encryption"] {
            proxy
                .wait_for(
                    &format!("the app asking on {conn} after: {what}"),
                    &serde_json::json!({
                        "path": ANY_SYNC, "token": reader_token, "since": since,
                        "body": format!(r#""conn_id":"{conn}""#),
                    }),
                    |syncs| (!syncs.is_empty()).then_some(()),
                )
                .await;
        }
        tokio::time::sleep(Duration::from_secs(2)).await;
        refused.extend(connections_since(&proxy, &reader_token, since, what).await);
        newest(&proxy).await
    };
    let mut since = newest(&proxy).await;

    // The app syncs, and reads what is written.
    for n in 1..=EACH {
        let text = format!("firing {n}: the app syncs");
        writer.send_with_a_new_key(&text).await;
        wait_for(&mut reader_items, "the message in the app", |i| {
            has_text(i, &text)
        })
        .await;
    }
    since = settled(since, "syncing", &mut refused).await;

    // A process is woken for each message beside the syncing app: the app holds the lock
    // on the keys, so the process leaves the keys to it.
    for n in 1..=EACH {
        let text = format!("firing {n}: woken beside the app");
        let event_id = writer.send_with_a_new_key(&text).await;
        let began = std::time::Instant::now();
        let woken = woken_for(&session, Some(&key), &room, &event_id, &text).await;
        eprintln!(
            "woken beside the syncing app: {} ms, {}",
            began.elapsed().as_millis(),
            if woken == Woken::Unknown {
                "unknown"
            } else {
                "read"
            }
        );
        wait_for(&mut reader_items, "the message in the app", |i| {
            has_text(i, &text)
        })
        .await;
        if woken == Woken::Unknown {
            let again = woken_for(&session, Some(&key), &room, &event_id, &text).await;
            assert_eq!(announced_by(again).0.text, text);
        }
    }
    since = settled(since, "woken beside the syncing app", &mut refused).await;

    // The app rests (Android's does out of sight) and syncs again.
    reader.stop_sync().await;
    writer
        .send_with_a_new_key("firing 1: while the app rests")
        .await;
    reader.start_sync().await;
    wait_for(&mut reader_items, "the message in the app", |i| {
        has_text(i, "firing 1: while the app rests")
    })
    .await;
    since = settled(since, "a rest", &mut refused).await;

    // The app pauses (iOS's does out of sight), and resumes with nothing woken meanwhile.
    pause(&reader, &reader_store).await;
    writer
        .send_with_a_new_key("firing 1: while the app is paused")
        .await;
    resume(&reader).await;
    wait_for(&mut reader_items, "the message in the app", |i| {
        has_text(i, "firing 1: while the app is paused")
    })
    .await;
    since = settled(since, "a pause", &mut refused).await;

    // The app pauses, a process is woken for each message and fetches its key, and the app
    // resumes.
    pause(&reader, &reader_store).await;
    let paused_at = newest(&proxy).await;
    let mut while_paused = Vec::new();
    for n in 1..=EACH {
        let text = format!("firing {n}: woken while the app is paused");
        let event_id = writer.send_with_a_new_key(&text).await;
        let woken = woken_for(&session, Some(&key), &room, &event_id, &text).await;
        assert_eq!(announced_by(woken).0.text, text);
        while_paused.push(text);
    }
    let resumed_at = newest(&proxy).await;
    resume(&reader).await;
    let all_read = paginate_until(&reader_timeline, &reader_items, |items| {
        while_paused
            .iter()
            .all(|text| has_text(items, text).is_some())
    })
    .await;
    assert!(
        all_read,
        "the app does not read what came while it was paused"
    );
    // The app's sync for keys goes on from where the woken processes left its connection,
    // not from where it stood itself before the pause: they began the connection anew, and
    // that position is from before. (A server that refuses such a position is counted
    // below; one that takes it, as Synapse does, is seen here.)
    let encryption = serde_json::json!({
        "path": ANY_SYNC, "token": reader_token, "body": r#""conn_id":"encryption""#,
        "bodies": true,
    });
    let before: Vec<String> = proxy
        .log(&encryption)
        .await
        .iter()
        .filter(|sync| sync.id <= paused_at)
        .filter_map(pos_of)
        .collect();
    let after_resume = proxy
        .wait_for(
            "the app's sync for keys after the resume",
            &encryption,
            |syncs| syncs.iter().find(|sync| sync.id > resumed_at).cloned(),
        )
        .await;
    assert!(
        pos_of(&after_resume).is_none_or(|pos| !before.contains(&pos)),
        "after the resume the app's sync for keys went on from where it stood before the \
         pause, a position from before the woken processes began its connection anew: \
         {after_resume:?}"
    );
    since = settled(since, "woken while the app was paused", &mut refused).await;

    // Woken as the app resumes: the two after the keys at once.
    pause(&reader, &reader_store).await;
    let text = "firing 1: woken as the app resumes";
    let event_id = writer.send_with_a_new_key(text).await;
    let (woken, resumed) = tokio::join!(
        woken_for(&session, Some(&key), &room, &event_id, text),
        reader.resume()
    );
    resumed.unwrap();
    wait_for(&mut reader_items, "the message in the app", |i| {
        has_text(i, text)
    })
    .await;
    if woken == Woken::Unknown {
        let again = woken_for(&session, Some(&key), &room, &event_id, text).await;
        assert_eq!(announced_by(again).0.text, text);
    }
    settled(since, "woken as the app resumed", &mut refused).await;

    assert!(
        refused.is_empty(),
        "the server forgot where a sync connection of the device stood: {refused:#?}"
    );
}

/// A fresh sign-in counts what came before it: the room list says how many messages wait and
/// that one names the user, though the sign-in brings only the last message of each room. It
/// said "1", and no mention, on 24 November (and against Synapse until 11 December). The
/// device has not seen the user's read position then: it pages the room back to the user's
/// own latest event, their joining (`unread_gaps.rs`), on either form of sliding sync. A room
/// read in part counts from the read receipt, which the sync gives with the room (`/v4/sync`
/// and Synapse's unstable form alike), not from the user's joining.
#[tokio::test(flavor = "multi_thread")]
#[allow(clippy::too_many_lines)] // one story, told in order
async fn a_fresh_sign_in_counts_what_came_before_it() {
    let Some(lab) = lab_url() else { return };
    let dir = tempfile::tempdir().unwrap();
    let store = StoreConfig {
        base: dir.path().to_str().unwrap().to_owned(),
        key: None,
    };
    let run = common::run();
    let (ivo_name, jet_name) = (format!("countivo{run}"), format!("countjet{run}"));
    register(&lab, &ivo_name, "ivo-secret-1").await;
    let jet = register(&lab, &jet_name, "jet-secret-1").await;
    let ivo_token = common::api_login(&lab, &ivo_name, "ivo-secret-1").await;
    let jet_token = common::api_login(&lab, &jet_name, "jet-secret-1").await;
    let http = reqwest::Client::new();
    // A room Ivo makes and Jet joins, over the plain API.
    let shared = |name: &'static str| {
        let (http, lab, ivo_token, jet_token, jet) = (
            http.clone(),
            lab.clone(),
            ivo_token.clone(),
            jet_token.clone(),
            jet.to_string(),
        );
        async move {
            let created: serde_json::Value = http
                .post(format!("{lab}/_matrix/client/v3/createRoom"))
                .bearer_auth(&ivo_token)
                .json(&serde_json::json!({"name": name, "preset": "private_chat", "invite": [jet]}))
                .send()
                .await
                .unwrap()
                .json()
                .await
                .unwrap();
            let room = created["room_id"].as_str().unwrap().to_owned();
            http.post(format!("{lab}/_matrix/client/v3/join/{room}"))
                .bearer_auth(&jet_token)
                .json(&serde_json::json!({}))
                .send()
                .await
                .unwrap()
                .error_for_status()
                .unwrap();
            room
        }
    };
    // Ivo says something in a room; gives the event's ID.
    let says = |room: String, n: String, content: serde_json::Value| {
        let (http, lab, ivo_token) = (http.clone(), lab.clone(), ivo_token.clone());
        async move {
            let sent: serde_json::Value = http
                .put(format!(
                    "{lab}/_matrix/client/v3/rooms/{room}/send/m.room.message/count-{n}"
                ))
                .bearer_auth(&ivo_token)
                .json(&content)
                .send()
                .await
                .unwrap()
                .error_for_status()
                .unwrap()
                .json()
                .await
                .unwrap();
            sent["event_id"].as_str().unwrap().to_owned()
        }
    };
    let line = |text: String| serde_json::json!({"msgtype": "m.text", "body": text});

    let room = shared("Counted").await;
    // Four lines, then one naming Jet, then one more, while Jet has no device that syncs.
    for n in 1..=6 {
        let content = if n == 5 {
            serde_json::json!({"msgtype": "m.text", "body": format!("{jet_name}, look"),
                "m.mentions": {"user_ids": [jet.to_string()]}})
        } else {
            line(format!("line {n}"))
        };
        says(room.clone(), format!("{run}-{n}"), content).await;
    }
    // Three lines Jet read elsewhere, then two more.
    let in_part = shared("Read in part").await;
    let mut read = String::new();
    for n in 1..=3 {
        read = says(
            in_part.clone(),
            format!("{run}-part-{n}"),
            line(format!("part {n}")),
        )
        .await;
    }
    http.post(format!(
        "{lab}/_matrix/client/v3/rooms/{in_part}/receipt/m.read/{read}"
    ))
    .bearer_auth(&jet_token)
    .json(&serde_json::json!({}))
    .send()
    .await
    .unwrap()
    .error_for_status()
    .unwrap();
    for n in 4..=5 {
        says(
            in_part.clone(),
            format!("{run}-part-{n}"),
            line(format!("part {n}")),
        )
        .await;
    }

    let (_jet, _jet_sub, mut jet_rooms) = syncing(&store, &lab, &jet_name, "jet-secret-1").await;
    let (counted, counted_in_part) =
        wait_for(&mut jet_rooms, "all six counted, and two", |rooms| {
            let counted = find(rooms, &room)
                .filter(|r| r.unread_notifications >= 6 && r.unread_mentions >= 1)?;
            let in_part = find(rooms, &in_part).filter(|r| r.unread_messages >= 2)?;
            Some((counted.clone(), in_part.clone()))
        })
        .await;
    // No more than came, either.
    assert_eq!(
        (
            counted.unread_messages,
            counted.unread_notifications,
            counted.unread_mentions
        ),
        (6, 6, 1),
        "{counted:?}"
    );
    assert_eq!(
        (
            counted_in_part.unread_messages,
            counted_in_part.unread_mentions
        ),
        (2, 0),
        "{counted_in_part:?}"
    );
}

/// A fresh sign-in draws the line above what is new under the user's own last message, in a
/// room in which they never read and have no `m.fully_read`: what they wrote is where they
/// had read up to. The SDK draws the line under the event of the user's latest receipt when
/// the timeline opens, which their own message is taken for once the device holds it; the
/// room is paged back to it for the count (`unread_gaps.rs`). Against Synapse it was not,
/// until 11 December 2026: there was no line, and the room counted 1. Where the message lies
/// further back than the conversation first shows, the line comes with it, as more is
/// loaded.
#[tokio::test(flavor = "multi_thread")]
#[allow(clippy::too_many_lines)] // one story, told in order
async fn a_fresh_sign_in_draws_the_new_line_under_ones_own_last_message() {
    let Some(lab) = lab_url() else { return };
    let dir = tempfile::tempdir().unwrap();
    let store = StoreConfig {
        base: dir.path().to_str().unwrap().to_owned(),
        key: None,
    };
    let run = common::run();
    let (kai_name, lou_name) = (format!("linekai{run}"), format!("linelou{run}"));
    let kai = register(&lab, &kai_name, "kai-secret-1").await;
    register(&lab, &lou_name, "lou-secret-1").await;
    let kai_token = common::api_login(&lab, &kai_name, "kai-secret-1").await;
    let lou_token = common::api_login(&lab, &lou_name, "lou-secret-1").await;
    let http = reqwest::Client::new();
    // A room Lou makes and Kai joins, over the plain API.
    let shared = |name: &'static str| {
        let (http, lab, kai_token, lou_token, kai) = (
            http.clone(),
            lab.clone(),
            kai_token.clone(),
            lou_token.clone(),
            kai.to_string(),
        );
        async move {
            let created: serde_json::Value = http
                .post(format!("{lab}/_matrix/client/v3/createRoom"))
                .bearer_auth(&lou_token)
                .json(&serde_json::json!({"name": name, "preset": "private_chat", "invite": [kai]}))
                .send()
                .await
                .unwrap()
                .error_for_status()
                .unwrap()
                .json()
                .await
                .unwrap();
            let room = created["room_id"].as_str().unwrap().to_owned();
            http.post(format!("{lab}/_matrix/client/v3/join/{room}"))
                .bearer_auth(&kai_token)
                .json(&serde_json::json!({}))
                .send()
                .await
                .unwrap()
                .error_for_status()
                .unwrap();
            room
        }
    };
    // Someone says something in a room, with no app of Kai's that syncs.
    let says = |token: String, room: String, text: String| {
        let (http, lab) = (http.clone(), lab.clone());
        async move {
            http.put(format!(
                "{lab}/_matrix/client/v3/rooms/{room}/send/m.room.message/{}",
                uuid_like(&text)
            ))
            .bearer_auth(&token)
            .json(&serde_json::json!({"msgtype": "m.text", "body": text}))
            .send()
            .await
            .unwrap()
            .error_for_status()
            .unwrap();
        }
    };

    // Lou asks, Kai answers, and five more come from Lou.
    let room = shared("Line").await;
    says(
        lou_token.clone(),
        room.clone(),
        "is the kiln free".to_owned(),
    )
    .await;
    says(kai_token.clone(), room.clone(), "after noon".to_owned()).await;
    for n in 1..=5 {
        says(lou_token.clone(), room.clone(), format!("since {n}")).await;
    }
    // And in another room, forty after Kai's answer: more than the conversation first shows.
    let far = shared("Far line").await;
    says(
        lou_token.clone(),
        far.clone(),
        "who has the glaze".to_owned(),
    )
    .await;
    says(kai_token.clone(), far.clone(), "I do".to_owned()).await;
    for n in 1..=40 {
        says(lou_token.clone(), far.clone(), format!("far {n}")).await;
    }

    let (kai_app, _kai_sub, mut kai_rooms) = syncing(&store, &lab, &kai_name, "kai-secret-1").await;
    // The rooms count what came after Kai's answers: the device holds the answers then.
    wait_for(&mut kai_rooms, "five unread, and forty", |rooms| {
        let five = find(rooms, &room)?.unread_messages == 5;
        let forty = find(rooms, &far)?.unread_messages == 40;
        (five && forty).then_some(())
    })
    .await;

    let (on_items, mut items) = channel::<Vec<TimelineItem>>();
    let _timeline = kai_app.open_timeline(&room, on_items).await.unwrap();
    wait_for(&mut items, "the line under Kai's answer", |items| {
        (texts_and_new_line(items)
            == [
                "is the kiln free",
                "after noon",
                "(new)",
                "since 1",
                "since 2",
                "since 3",
                "since 4",
                "since 5",
            ])
        .then_some(())
    })
    .await;

    let (on_far, mut far_items) = channel::<Vec<TimelineItem>>();
    let far_timeline = kai_app.open_timeline(&far, on_far).await.unwrap();
    let started = std::time::Instant::now();
    loop {
        let shown = texts_and_new_line(&far_items.borrow_and_update());
        let at = shown.iter().position(|text| text == "(new)");
        if let Some(at) = at
            && at > 0
            && shown[at - 1] == "I do"
            && shown.get(at + 1).map(String::as_str) == Some("far 1")
        {
            assert_eq!(shown.iter().filter(|text| *text == "(new)").count(), 1);
            assert_eq!(shown.last().map(String::as_str), Some("far 40"));
            break;
        }
        assert!(started.elapsed() < TIMEOUT, "the line far back: {shown:?}");
        // (Loaded a page at a time as far as Kai's answer, as a reader scrolls up.)
        if !shown.iter().any(|text| text == "I do") {
            far_timeline.paginate_backwards(30).await.unwrap();
        }
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
}

/// Opened before the device has paged the room back to the user's own last message (at
/// once after a fresh sign-in), a conversation draws the line above what is new under that
/// message as soon as it is loaded. The SDK draws its line only as a timeline opens, and
/// drew none then (December 2026). Here the room's pages are held at the proxy until the
/// conversation is open.
#[tokio::test(flavor = "multi_thread")]
async fn the_new_line_comes_under_ones_own_message_loaded_after_opening() {
    let Some(lab) = lab_url() else { return };
    // Mia through the proxy, which holds the pages of the room she asks for.
    let proxy = Proxy::start(&lab);
    let dir = tempfile::tempdir().unwrap();
    let store = StoreConfig {
        base: dir.path().to_str().unwrap().to_owned(),
        key: None,
    };
    let run = common::run();
    let (mia_name, ned_name) = (format!("linemia{run}"), format!("linened{run}"));
    let mia = register(&lab, &mia_name, "mia-secret-1").await;
    register(&lab, &ned_name, "ned-secret-1").await;
    let mia_token = common::api_login(&lab, &mia_name, "mia-secret-1").await;
    let ned_token = common::api_login(&lab, &ned_name, "ned-secret-1").await;
    let http = reqwest::Client::new();
    let created: serde_json::Value = http
        .post(format!("{lab}/_matrix/client/v3/createRoom"))
        .bearer_auth(&ned_token)
        .json(&serde_json::json!({"name": "Late line", "preset": "private_chat", "invite": [mia]}))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    let room = created["room_id"].as_str().unwrap().to_owned();
    http.post(format!("{lab}/_matrix/client/v3/join/{room}"))
        .bearer_auth(&mia_token)
        .json(&serde_json::json!({}))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap();
    let mut said = vec![
        (ned_token.clone(), "the clay came".to_owned()),
        (mia_token, "I will fetch it".to_owned()),
    ];
    said.extend((1..=4).map(|n| (ned_token.clone(), format!("since {n}"))));
    for (token, text) in &said {
        http.put(format!(
            "{lab}/_matrix/client/v3/rooms/{room}/send/m.room.message/{}",
            uuid_like(text)
        ))
        .bearer_auth(token)
        .json(&serde_json::json!({"msgtype": "m.text", "body": text}))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap();
    }

    let held = proxy
        .add(&serde_json::json!({"action": "hold", "path": "/messages"}))
        .await;
    let (mia_app, _mia_sub, mut mia_rooms) =
        syncing(&store, proxy.url(), &mia_name, "mia-secret-1").await;
    wait_for(&mut mia_rooms, "the room, its newest message", |rooms| {
        (find(rooms, &room)?.latest.as_ref()?.text == "since 4").then_some(())
    })
    .await;
    let (on_items, mut items) = channel::<Vec<TimelineItem>>();
    let _timeline = mia_app.open_timeline(&room, on_items).await.unwrap();
    proxy.remove(held).await;
    wait_for(&mut items, "the line under Mia's answer", |items| {
        (texts_and_new_line(items)
            == [
                "the clay came",
                "I will fetch it",
                "(new)",
                "since 1",
                "since 2",
                "since 3",
                "since 4",
            ])
        .then_some(())
    })
    .await;
}

/// How many messages came in while the app was away, counted when it comes back. On iOS
/// the app is paused from the moment it leaves the screen; overnight many messages come
/// into rooms it had read. The sync then brings each room of the list its newest event
/// only, and says "limited". The device had seen the event its read receipt is on, and
/// counted what follows it among what it holds: that newest event alone. Every room said
/// "1".
async fn counts_what_came_while_away(encrypted: bool) {
    let Some(lab) = lab_url() else { return };
    let dir = tempfile::tempdir().unwrap();
    let store = StoreConfig {
        base: dir.path().join("writer").to_str().unwrap().to_owned(),
        key: None,
    };
    let reader_store = StoreConfig {
        base: dir.path().join("reader").to_str().unwrap().to_owned(),
        key: None,
    };
    let (mut writer, reader, _reader_sub, mut reader_rooms) = Box::pin(writer_and_reader(
        &lab,
        (&store, &reader_store),
        if encrypted {
            ("awaysealer", "awaysealed")
        } else {
            ("awaywriter", "awayreader")
        },
        "Away",
        encrypted,
    ))
    .await;
    let room = writer.room.clone();
    writer.send("read before").await;
    // The reader sees it in the list and marks the room read from there: the room stays
    // one of the list, as every room but the one opened last is.
    wait_for(&mut reader_rooms, "the first message, unread", |rooms| {
        find(rooms, &room)
            .filter(|r| r.unread_messages == 1)
            .map(|_| ())
    })
    .await;
    reader.mark_room_unread(&room, false).await.unwrap();
    wait_for(&mut reader_rooms, "the room read", |rooms| {
        find(rooms, &room)
            .filter(|r| r.unread_messages == 0 && r.unread_notifications == 0)
            .map(|_| ())
    })
    .await;

    pause(&reader, &reader_store).await;
    let away: u64 = 12;
    for n in 1..=away {
        writer.send(&format!("while away {n}")).await;
    }
    resume(&reader).await;

    let last = format!("while away {away}");
    wait_for(
        &mut reader_rooms,
        "the newest message in the list",
        |rooms| {
            find(rooms, &room)
                .filter(|r| r.latest.as_ref().is_some_and(|l| l.text == last))
                .map(|_| ())
        },
    )
    .await;
    let counted = wait_for(&mut reader_rooms, "all that came counted", |rooms| {
        find(rooms, &room)
            .filter(|r| r.unread_messages >= away && r.unread_notifications >= away)
            .cloned()
    })
    .await;
    // Not more than came either: nothing else was said.
    assert_eq!(counted.unread_messages, away, "{counted:?}");
    // And the device counts it all itself, once it has paged back to what was read (also
    // where the server gives no counts, and where it cannot read the room).
    let sdk_room = reader
        .client()
        .get_room(&matrix_sdk::ruma::RoomId::parse(&room).unwrap())
        .unwrap();
    let started = std::time::Instant::now();
    while sdk_room.read_receipts().num_unread != away {
        assert!(
            started.elapsed() < TIMEOUT,
            "the device's own count: {:?}",
            sdk_room.read_receipts()
        );
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    eprintln!(
        "{:>6} ms  counted by the device itself",
        started.elapsed().as_millis()
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn counts_what_came_while_away_in_a_room() {
    Box::pin(counts_what_came_while_away(false)).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn counts_what_came_while_away_in_an_encrypted_room() {
    Box::pin(counts_what_came_while_away(true)).await;
}

/// What waits to be read in a room, for a voice assistant to read out (Siri, in the car with
/// CarPlay): the messages of others since the read receipt, oldest first, each with who
/// wrote it and the room's name; a correction as the message now reads, not as one more;
/// also what came while the app was away, in more than one answer of the sync can hold;
/// and nothing once the room is read.
#[allow(clippy::too_many_lines)] // one story, told in order
async fn reads_out_what_waits(encrypted: bool) {
    let Some(lab) = lab_url() else { return };
    let dir = tempfile::tempdir().unwrap();
    let store = StoreConfig {
        base: dir.path().join("writer").to_str().unwrap().to_owned(),
        key: None,
    };
    let reader_store = StoreConfig {
        base: dir.path().join("reader").to_str().unwrap().to_owned(),
        key: None,
    };
    let (mut writer, reader, _reader_sub, mut reader_rooms) = Box::pin(writer_and_reader(
        &lab,
        (&store, &reader_store),
        if encrypted {
            ("outsealer", "outsealed")
        } else {
            ("outwriter", "outreader")
        },
        "Read out",
        encrypted,
    ))
    .await;
    let room = writer.room.clone();
    writer.send("read before").await;
    wait_for(&mut reader_rooms, "the first message, unread", |rooms| {
        find(rooms, &room)
            .filter(|r| r.unread_messages == 1)
            .map(|_| ())
    })
    .await;
    reader.mark_room_unread(&room, false).await.unwrap();
    wait_for(&mut reader_rooms, "the room read", |rooms| {
        find(rooms, &room)
            .filter(|r| r.unread_messages == 0)
            .map(|_| ())
    })
    .await;
    nothing_waits(&reader, &room).await;

    for text in ["the kiln is hot", "bring the glaze", "and the tongs"] {
        writer.send(text).await;
    }
    let second = writer
        .items
        .borrow()
        .iter()
        .find_map(|item| match item {
            TimelineItem::Event { id, .. } if text_of(item) == Some("bring the glaze") => {
                Some(id.clone())
            }
            _ => None,
        })
        .unwrap();
    writer
        .timeline
        .edit(&second, "bring the celadon glaze")
        .await
        .unwrap();
    wait_for(&mut reader_rooms, "all three unread", |rooms| {
        find(rooms, &room)
            .filter(|r| r.unread_messages == 3)
            .map(|_| ())
    })
    .await;
    let texts = |said: &[Announcement]| said.iter().map(|a| a.text.clone()).collect::<Vec<_>>();
    let started = std::time::Instant::now();
    let unread = loop {
        let unread = reader.unread_messages(&room, 25).await.unwrap();
        if texts(&unread).get(1).map(String::as_str) == Some("bring the celadon glaze") {
            break unread;
        }
        assert!(started.elapsed() < TIMEOUT, "the correction: {unread:?}");
        tokio::time::sleep(Duration::from_millis(100)).await;
    };
    assert_eq!(
        texts(&unread),
        [
            "the kiln is hot",
            "bring the celadon glaze",
            "and the tongs"
        ]
    );
    for said in &unread {
        assert_eq!(said.sender.user_id, writer.id.as_str(), "{said:?}");
        assert_eq!(said.room_id, room);
        assert_eq!(said.room_name, "Read out");
        assert!(said.event_id.is_some() && !said.is_invitation, "{said:?}");
    }
    assert!(
        unread
            .windows(2)
            .all(|two| two[0].timestamp <= two[1].timestamp)
    );
    // The newest, where fewer are asked for.
    assert_eq!(
        texts(&reader.unread_messages(&room, 2).await.unwrap()),
        ["bring the celadon glaze", "and the tongs"]
    );

    // Away meanwhile: more than one answer of the sync holds, all of it read out after.
    pause(&reader, &reader_store).await;
    let away = 12;
    for n in 1..=away {
        writer.send(&format!("while away {n}")).await;
    }
    resume(&reader).await;
    let last = format!("while away {away}");
    let started = std::time::Instant::now();
    let unread = loop {
        let unread = reader.unread_messages(&room, 25).await.unwrap();
        if unread.len() == 3 + away && unread.last().is_some_and(|a| a.text == last) {
            break unread;
        }
        assert!(
            started.elapsed() < TIMEOUT,
            "what came while away: {:?}",
            texts(&unread)
        );
        tokio::time::sleep(Duration::from_millis(100)).await;
    };
    assert_eq!(
        texts(&unread)[..3],
        [
            "the kiln is hot",
            "bring the celadon glaze",
            "and the tongs"
        ]
    );
    assert_eq!(texts(&unread)[3], "while away 1");

    reader.mark_room_unread(&room, false).await.unwrap();
    nothing_waits(&reader, &room).await;
}

/// Asks what waits to be read in `room` until nothing does: the read receipt counts once
/// the sync has brought it back.
async fn nothing_waits(app: &App, room: &str) {
    let started = std::time::Instant::now();
    loop {
        let unread = app.unread_messages(room, 25).await.unwrap();
        if unread.is_empty() {
            return;
        }
        assert!(started.elapsed() < TIMEOUT, "still unread: {unread:?}");
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn reads_out_what_waits_in_a_room() {
    Box::pin(reads_out_what_waits(false)).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn reads_out_what_waits_in_an_encrypted_room() {
    Box::pin(reads_out_what_waits(true)).await;
}

/// On a device signed in after the messages came, which was given each room's newest event
/// alone and saw no read receipt where they begin, what waits is read out as far back as the
/// room's row counts: more is paged back for it, to the reader's joining.
#[tokio::test(flavor = "multi_thread")]
async fn reads_out_what_waits_on_a_device_signed_in_after() {
    let Some(lab) = lab_url() else { return };
    let dir = tempfile::tempdir().unwrap();
    let store = StoreConfig {
        base: dir.path().join("writer").to_str().unwrap().to_owned(),
        key: None,
    };
    let reader_store = StoreConfig {
        base: dir.path().join("reader").to_str().unwrap().to_owned(),
        key: None,
    };
    let (mut writer, reader, _reader_sub, _reader_rooms) = Box::pin(writer_and_reader(
        &lab,
        (&store, &reader_store),
        ("laterwriter", "laterreader"),
        "Later",
        false,
    ))
    .await;
    let room = writer.room.clone();
    let reader_name = reader.client().user_id().unwrap().localpart().to_owned();
    drop(reader);
    for text in ["one", "two", "three"] {
        writer.send(text).await;
    }
    let fresh_store = StoreConfig {
        base: dir.path().join("fresh").to_str().unwrap().to_owned(),
        key: None,
    };
    let (fresh, _fresh_sub, mut fresh_rooms) =
        syncing(&fresh_store, &lab, &reader_name, "reader-secret-1").await;
    wait_for(&mut fresh_rooms, "the room, its newest message", |rooms| {
        (find(rooms, &room)?.latest.as_ref()?.text == "three").then_some(())
    })
    .await;
    let started = std::time::Instant::now();
    loop {
        let unread = fresh.unread_messages(&room, 25).await.unwrap();
        let texts: Vec<_> = unread.iter().map(|a| a.text.as_str()).collect();
        if texts == ["one", "two", "three"] {
            break;
        }
        assert!(
            started.elapsed() < TIMEOUT,
            "what waits on the new device: {texts:?}"
        );
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    // And the row says as much.
    wait_for(&mut fresh_rooms, "the room, three unread", |rooms| {
        find(rooms, &room)
            .filter(|r| r.unread_messages == 3)
            .map(|_| ())
    })
    .await;
}

/// A read receipt further back than the filling of gaps pages is given up on until it
/// moves. In a lively room the user does not read, every answer of the sync can be limited
/// (two messages between answers are enough), and each would page back as far again for
/// nothing: the SDK lets go of what came before each gap. The room goes on counting more than
/// a hundred: by the server's counts where it gives them, else by what the device counted
/// before the gap and what came after it.
#[tokio::test(flavor = "multi_thread")]
#[allow(clippy::too_many_lines)] // one story, told in order
async fn a_read_receipt_far_back_is_given_up_on() {
    let Some(lab) = lab_url() else { return };
    let dir = tempfile::tempdir().unwrap();
    let store = StoreConfig {
        base: dir.path().join("writer").to_str().unwrap().to_owned(),
        key: None,
    };
    let reader_store = StoreConfig {
        base: dir.path().join("reader").to_str().unwrap().to_owned(),
        key: None,
    };
    let (mut writer, reader, _reader_sub, mut reader_rooms) = Box::pin(writer_and_reader(
        &lab,
        (&store, &reader_store),
        ("farwriter", "farreader"),
        "Far",
        false,
    ))
    .await;
    let room = writer.room.clone();
    writer.send("read here").await;
    wait_for(&mut reader_rooms, "the first message, unread", |rooms| {
        find(rooms, &room)
            .filter(|r| r.unread_messages == 1)
            .map(|_| ())
    })
    .await;
    reader.mark_room_unread(&room, false).await.unwrap();
    wait_for(&mut reader_rooms, "the room read", |rooms| {
        find(rooms, &room)
            .filter(|r| r.unread_messages == 0)
            .map(|_| ())
    })
    .await;
    let token = common::token(&writer.app);
    let http = reqwest::Client::new();
    // Sends a message as the writer; the ID the server gave it.
    let says = |text: String| {
        let (http, token, lab, room) = (http.clone(), token.clone(), lab.clone(), room.clone());
        async move {
            let sent: serde_json::Value = http
                .put(format!(
                    "{lab}/_matrix/client/v3/rooms/{room}/send/m.room.message/{}",
                    uuid_like(&text)
                ))
                .bearer_auth(&token)
                .json(&serde_json::json!({"msgtype": "m.text", "body": text}))
                .send()
                .await
                .unwrap()
                .error_for_status()
                .unwrap()
                .json()
                .await
                .unwrap();
            sent["event_id"].as_str().expect("an event ID").to_owned()
        }
    };
    // Waits until the filler has handled more limited answers than `before`, and gives its counts.
    let handled_after = |before: u64| {
        let reader = &reader;
        async move {
            let started = std::time::Instant::now();
            loop {
                let (handled, pages) = reader.gaps_filled();
                if handled > before {
                    return (handled, pages);
                }
                assert!(started.elapsed() < TIMEOUT, "no limited answer handled");
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
        }
    };

    // A hundred and fifty while the app is away: more than four pages of thirty. Handed out
    // before it is back, so that they come in one answer (`common::Handout`).
    pause(&reader, &reader_store).await;
    let mut handout = common::Handout::open(&lab, &common::token(&reader), &room).await;
    let mut newest = String::new();
    for n in 1..=150 {
        newest = says(format!("far {n}")).await;
    }
    handout.events(&[&newest]).await;
    let (handled, _) = reader.gaps_filled();
    resume(&reader).await;
    wait_for(&mut reader_rooms, "the newest in the list", |rooms| {
        (find(rooms, &room)?.latest.as_ref()?.text == "far 150").then_some(())
    })
    .await;
    let (handled, pages) = handled_after(handled).await;
    assert!(pages <= 4, "{pages} pages for the first gap");
    // More than a hundred counted, which the list shows as "99+": by the server where it
    // gives counts, else by the device from what the four pages brought.
    let first = wait_for(&mut reader_rooms, "more than a hundred counted", |rooms| {
        find(rooms, &room)
            .filter(|r| r.unread_messages >= 100)
            .map(|r| r.unread_messages)
    })
    .await;

    // Two more while it is away again: a limited answer once more, and no page asked for.
    // In one answer: of two that the server hands out apart, neither answer is limited
    // (with the machine busy, 2026-12-12).
    pause(&reader, &reader_store).await;
    let one_more = says("one more".to_owned()).await;
    let and_another = says("and another".to_owned()).await;
    handout.events(&[&one_more, &and_another]).await;
    resume(&reader).await;
    wait_for(&mut reader_rooms, "the newest in the list again", |rooms| {
        (find(rooms, &room)?.latest.as_ref()?.text == "and another").then_some(())
    })
    .await;
    let (_, again) = handled_after(handled).await;
    assert_eq!(
        again, pages,
        "pages asked for again for a receipt given up on"
    );
    // Still counted after the gap, though the SDK let go of what it had paged back: by the
    // server where it gives counts; else what the device counted before the gap, and the
    // newest message after it (the one before it is in the gap).
    let at_least = if common::server_counts_unread(&lab).await {
        152
    } else {
        first + 1
    };
    wait_for(&mut reader_rooms, "all of it counted", |rooms| {
        find(rooms, &room)
            .filter(|r| r.unread_messages >= at_least)
            .map(|_| ())
    })
    .await;
}

/// A transaction ID made of the words of a message, for messages sent over the API.
fn uuid_like(text: &str) -> String {
    format!("{}-{}", common::run(), text.replace(' ', "-"))
}

/// The account's identity (cross-signing) as `app` hears of it from the server, once there is one.
async fn own_identity(app: &App) -> matrix_sdk::encryption::identities::UserIdentity {
    let own = UserId::parse(app.user_id()).unwrap();
    let started = std::time::Instant::now();
    loop {
        if let Ok(Some(identity)) = app.client().encryption().request_user_identity(&own).await {
            return identity;
        }
        assert!(started.elapsed() < TIMEOUT, "no identity for {own}");
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

/// Asking someone into an encrypted room from a device that is not verified yet. The SDK
/// first hands the newcomer the keys to what was said before (MSC4268), which it does only
/// from a verified device, and when that failed it sent no invitation at all: "Encryption
/// failed because your device is not verified". The invitation goes out all the same.
///
/// And the next message reaches the newcomer, though it is sent before the sync brings the
/// invitation, while others talk in the room: the member list is read again first. Until
/// 2026-12-19 the core marked that without the state store's lock, and one of the SDK's own
/// writers of the room's info (a sync, the latest event, the read receipts) that was under
/// way then could undo the mark (`docs/upstream/sdk-invite-member-reload-mark-lost.md`).
#[tokio::test(flavor = "multi_thread")]
#[allow(clippy::too_many_lines)] // one story, told in order
async fn someone_is_asked_in_from_a_device_not_verified_yet() {
    let Some(lab) = lab_url() else { return };
    let dir = tempfile::tempdir().unwrap();
    let store = StoreConfig {
        base: dir.path().to_str().unwrap().to_owned(),
        key: None,
    };
    let fenna_name = format!("fenna{}", common::run());
    register(&lab, &fenna_name, "fenna-secret-1").await;
    let otje_name = format!("otje{}", common::run());
    let otje_id = register(&lab, &otje_name, "otje-secret-1").await;

    // The first device gives the account its identity; the second knows that identity, but
    // nothing has verified the second by it.
    // (The identity is with the server before the second signs in: `common::sign_in`.)
    let (first, _first_sub, _first_rooms) =
        syncing(&store, &lab, &fenna_name, "fenna-secret-1").await;
    own_identity(&first).await;
    let (second, _second_sub, _second_rooms) =
        syncing(&store, &lab, &fenna_name, "fenna-secret-1").await;
    assert!(!own_identity(&second).await.is_verified());
    let (otje, _otje_sub, mut otje_rooms) =
        syncing(&store, &lab, &otje_name, "otje-secret-1").await;

    // Something said before, so that there are keys to hand over.
    let room = second
        .create_room(Some("Unverified"), &[], true, None)
        .await
        .unwrap();
    let (on_items, mut items) = channel::<Vec<TimelineItem>>();
    let timeline = second.open_timeline(&room, on_items).await.unwrap();
    timeline.send_text("before otje").await.unwrap();
    wait_while_sending(&mut items, "the message to reach the server", |items| {
        is_sent(items, "before otje")
    })
    .await;

    // The first device talks in the room while otje is asked in, so that the second one's
    // sync, and what the SDK keeps of the room's latest event and read receipts, write the
    // room's info all the while.
    let said = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let talking = tokio::spawn(talk(lab.clone(), token(&first), room.clone(), said.clone()));
    wait_for(&mut items, "the first device's talk, heard", |items| {
        has_text(items, "talk 2")
    })
    .await;
    let (asked, said_before) = (
        std::time::Instant::now(),
        said.load(std::sync::atomic::Ordering::Relaxed),
    );
    second.invite(&room, otje_id.as_str()).await.unwrap();
    let (asked, said) = (
        asked.elapsed().as_millis(),
        said.load(std::sync::atomic::Ordering::Relaxed) - said_before,
    );
    // A writer of the room's info that was under way as the invitation went out holds the
    // store's lock until it is done; with the lock taken here after it, what it set back is
    // there to see. Either the members are to be read again before the next message, or the
    // second device knows already that otje is invited: else the next message would not be
    // encrypted for him.
    let room_id = matrix_sdk::ruma::RoomId::parse(&room).unwrap();
    let at_second = second.client().get_room(&room_id).unwrap();
    at_second
        .update_room_info(|info| (info, matrix_sdk_base::RoomInfoNotableUpdateReasons::empty()))
        .await;
    let to_read_again = !at_second.are_members_synced();
    let known = at_second
        .members_no_sync(matrix_sdk::RoomMemberships::INVITE)
        .await
        .unwrap()
        .iter()
        .any(|m| m.user_id().as_str() == otje_id.as_str());
    eprintln!(
        "asked in after {asked} ms, {said} said meanwhile; then members to be read again: {to_read_again}, otje known: {known}"
    );
    assert!(
        to_read_again || known,
        "the members are not read again before the next message, which otje would not read"
    );
    timeline.send_text("after otje").await.unwrap();
    talking.abort();

    wait_for(&mut otje_rooms, "otje's invitation", |rooms| {
        find(rooms, &room)
            .filter(|r| r.membership == Membership::Invited)
            .map(|_| ())
    })
    .await;
    otje.join_room(&room).await.unwrap();
    let (on_his, mut his) = channel::<Vec<TimelineItem>>();
    let _his_timeline = otje.open_timeline(&room, on_his).await.unwrap();
    wait_for(
        &mut his,
        "the message sent right after the invitation, read",
        |items| has_text(items, "after otje"),
    )
    .await;
}

/// Says one thing after another in `room` over the plain API, as the device of `token`,
/// until the task is stopped; counts in `said` what the server took.
async fn talk(
    lab: String,
    token: String,
    room: String,
    said: std::sync::Arc<std::sync::atomic::AtomicUsize>,
) {
    let http = reqwest::Client::new();
    let mut n = 0_u32;
    loop {
        let text = format!("talk {n}");
        n += 1;
        let sent = http
            .put(format!(
                "{lab}/_matrix/client/v3/rooms/{room}/send/m.room.message/{}",
                uuid_like(&text)
            ))
            .bearer_auth(&token)
            .json(&serde_json::json!({ "msgtype": "m.text", "body": text }))
            .send()
            .await;
        if sent.is_ok_and(|r| r.status().is_success()) {
            said.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

/// Asked into an encrypted room whose members read all of its history, a newcomer reads
/// what was said before they came: whoever invited them handed them its keys (MSC4268).
/// Each such message says by whom, as Element X marks it; one said after they came says
/// nothing of the kind. The room's details say how much of its history members read, and
/// follow when that changes.
#[tokio::test(flavor = "multi_thread")]
#[allow(clippy::too_many_lines)] // one story, told in order
async fn the_history_of_an_encrypted_room_is_shared_with_whoever_is_invited() {
    let Some(lab) = lab_url() else { return };
    let dir = tempfile::tempdir().unwrap();
    let store = StoreConfig {
        base: dir.path().to_str().unwrap().to_owned(),
        key: None,
    };
    let run = common::run();
    let (hilde_name, joost_name) = (format!("hildeshare{run}"), format!("joostshare{run}"));
    let hilde_id = register(&lab, &hilde_name, "ezra-secret-1").await;
    let joost_id = register(&lab, &joost_name, "jorn-secret-1").await;
    // Each signs in on a device of their own, which gives their account its identity: the
    // keys go only from a device its owner vouches for, to the devices the newcomer has
    // when they are asked in.
    let (hilde, _hilde_sub, _hilde_rooms) =
        syncing(&store, &lab, &hilde_name, "ezra-secret-1").await;
    own_identity(&hilde).await;
    hilde.set_display_name("Hilde Kiln").await.unwrap();
    let (joost, _joost_sub, mut joost_rooms) =
        syncing(&store, &lab, &joost_name, "jorn-secret-1").await;
    own_identity(&joost).await;

    let room = hilde
        .create_room(Some("Kept history"), &[], true, None)
        .await
        .unwrap();
    let (on_details, mut details) = channel::<Option<RoomDetails>>();
    let _details_sub = hilde
        .subscribe_room_details(&room, Box::new(move |d| on_details(Some(d))))
        .unwrap();
    // As a room is made here: its members read all of it, also what came before them.
    wait_for(&mut details, "the room's history, for members", |d| {
        (d.as_ref()?.history == History::Everything).then_some(())
    })
    .await;
    let (on_items, mut items) = channel::<Vec<TimelineItem>>();
    let timeline = hilde.open_timeline(&room, on_items).await.unwrap();
    timeline.send_text("glaze fired at 1240").await.unwrap();
    wait_while_sending(&mut items, "the message to reach the server", |items| {
        is_sent(items, "glaze fired at 1240")
    })
    .await;

    hilde.invite(&room, joost_id.as_str()).await.unwrap();
    wait_for(&mut joost_rooms, "joost's invitation", |rooms| {
        find(rooms, &room)
            .filter(|r| r.membership == Membership::Invited)
            .map(|_| ())
    })
    .await;
    joost.join_room(&room).await.unwrap();
    let (on_his, mut his) = channel::<Vec<TimelineItem>>();
    let his_timeline = joost.open_timeline(&room, on_his).await.unwrap();
    // What was said before he came: read, and marked as shared by Hilde.
    let shared = wait_for(
        &mut his,
        "the message from before, read and shared",
        |items| {
            items.iter().find_map(|item| match item {
                TimelineItem::Event { shared_by, .. }
                    if text_of(item) == Some("glaze fired at 1240") =>
                {
                    shared_by.clone()
                }
                _ => None,
            })
        },
    )
    .await;
    assert_eq!(shared.user_id, hilde_id.as_str());
    assert_eq!(shared.display_name.as_deref(), Some("Hilde Kiln"));
    // What is said after he came reaches him as it is: not shared by anyone.
    timeline
        .send_text("and the next one at 1260")
        .await
        .unwrap();
    let after = wait_for(&mut his, "the message after, read", |items| {
        items.iter().find_map(|item| match item {
            TimelineItem::Event { shared_by, .. }
                if text_of(item) == Some("and the next one at 1260") =>
            {
                Some(shared_by.clone())
            }
            _ => None,
        })
    })
    .await;
    assert_eq!(after, None, "said after he came, not shared");

    // Members from the moment they joined, from now on: the details follow.
    hilde
        .set_history(&room, History::SinceJoined)
        .await
        .unwrap();
    wait_for(&mut details, "the room's history, since joining", |d| {
        (d.as_ref()?.history == History::SinceJoined).then_some(())
    })
    .await;
    drop(his_timeline);
}

/// A sliding sync request, as the `path` of a proxy query: the older form (Synapse,
/// asaroton) or the accepted one (`/v4/sync`).
const ANY_SYNC: &str = "(simplified_msc3575|/v4)/sync";
/// How long a client is watched doing nothing.
const IDLE: Duration = Duration::from_secs(60);
/// The most sync requests one connection may make in [`IDLE`]. With the 30-second long poll
/// the core asks for, two or three; a server may answer one early, as it may when it has
/// something after all.
const MOST_SYNCS_WHEN_IDLE: usize = 8;
/// An answer that comes back sooner than this was not held as a long poll.
const AT_ONCE_MS: u64 = 1000;
/// The most answers in a row that may come back at once while nothing happens.
const MOST_AT_ONCE_IN_A_ROW: usize = 3;

/// The sync requests of one sliding sync connection (`room-list` or `encryption`) that the
/// proxy saw after its log entry `since`, oldest first.
async fn syncs_of(proxy: &Proxy, conn_id: &str, since: u64) -> Vec<Passed> {
    proxy
        .log(&serde_json::json!({
            "path": ANY_SYNC,
            "body": format!(r#""conn_id":"{conn_id}""#),
            "since": since,
        }))
        .await
}

/// The id of the newest request the proxy has seen: what a later query starts after.
async fn newest(proxy: &Proxy) -> u64 {
    proxy
        .log(&serde_json::json!({}))
        .await
        .last()
        .map_or(0, |p| p.id)
}

/// The longest run of requests that were answered at once, one after the other.
fn most_at_once_in_a_row(syncs: &[Passed]) -> usize {
    let (mut longest, mut run) = (0, 0);
    for sync in syncs {
        if sync.ms.is_some_and(|ms| ms < AT_ONCE_MS) {
            run += 1;
            longest = longest.max(run);
        } else {
            run = 0;
        }
    }
    longest
}

/// A client with nothing to do is quiet: each of its sync connections waits at the server
/// (a long poll), and asks again when that ends. Checked after the connection has started
/// again, as on every reload of the web page, every start of an app and after the server
/// forgot where the connection stood (`M_UNKNOWN_POS`): the room list's connection then
/// begins without a `pos`, with the `conn_id` it had. A server that answered every request at
/// once after that (all rooms anew, with the same `pos`) kept a web client at some fifteen
/// requests a second per device, and every other check stayed green: messages still
/// arrived. This one counts what the client asks of the server, through the lab proxy, while
/// nothing happens. Skipped with the known issue `sliding-sync-not-held-after-restart`.
#[tokio::test(flavor = "multi_thread")]
#[allow(clippy::too_many_lines)] // one story, told in order
async fn an_idle_client_is_quiet_after_its_connection_starts_again() {
    let Some(lab) = lab_url() else { return };
    if common::known_issue("sliding-sync-not-held-after-restart") {
        return;
    }
    let proxy = Proxy::start(&lab);
    let dir = tempfile::tempdir().unwrap();
    let store = StoreConfig {
        base: dir.path().to_str().unwrap().to_owned(),
        key: None,
    };
    let run = common::run();
    // Names of this test's own: another test registers "ida" in the same run.
    let (ida_name, jak_name) = (format!("quietida{run}"), format!("quietjak{run}"));
    register(&lab, &ida_name, "ida-secret-1").await;
    let jak_id = register(&lab, &jak_name, "jak-secret-1").await;
    // Ida at the lab server itself; Jak, whose requests are counted, through the proxy.
    let (ida, _ida_sub, mut ida_rooms) = syncing(&store, &lab, &ida_name, "ida-secret-1").await;
    let (jak, jak_sub, mut jak_rooms) =
        syncing(&store, proxy.url(), &jak_name, "jak-secret-1").await;

    // A conversation with a message and a reaction to it, open on Jak's side.
    let room = ida
        .create_room(Some("Quiet"), &[jak_id.to_string()], true, None)
        .await
        .unwrap();
    wait_for(&mut jak_rooms, "jak's invitation", |rooms| {
        find(rooms, &room)
            .filter(|r| r.membership == Membership::Invited)
            .map(|_| ())
    })
    .await;
    jak.join_room(&room).await.unwrap();
    wait_for(&mut ida_rooms, "jak in the room", |rooms| {
        find(rooms, &room)
            .filter(|r| r.member_count == 2)
            .map(|_| ())
    })
    .await;
    wait_until_reachable(&lab, &jak).await;
    let (on_items, mut ida_items) = channel::<Vec<TimelineItem>>();
    let ida_timeline = ida.open_timeline(&room, on_items).await.unwrap();
    let (on_items, mut jak_items) = channel::<Vec<TimelineItem>>();
    let jak_timeline = jak.open_timeline(&room, on_items).await.unwrap();
    ida_timeline.send_text("anyone there?").await.unwrap();
    let message = wait_for(&mut jak_items, "ida's message at jak", |items| {
        sent_message(items, "anyone there?")
    })
    .await;
    jak_timeline.toggle_reaction(&message, "👋").await.unwrap();
    wait_for(&mut ida_items, "jak's reaction at ida", |items| {
        (reaction(items, "anyone there?", "👋") == Some((1, false))).then_some(())
    })
    .await;
    // Nothing more happens in the room from here on.
    drop(ida_timeline);
    ida.stop_sync().await;

    // Jak's app starts again, as a reload of the page does: the same device and store, and
    // a sliding sync begun anew, with the conversation open again.
    let session = jak.session().clone();
    drop(jak_timeline);
    drop(jak_sub);
    // (Put away, so that nothing of it writes to the store once the app restored on it has
    // loaded from there: one app on a store at a time, docs/ARCHITECTURE.md.)
    jak.put_away().await.unwrap();
    drop(jak);
    let restarted = newest(&proxy).await;
    let jak = App::restore(session, None).await.unwrap();
    let (on_rooms, mut jak_rooms) = channel::<Vec<RoomSummary>>();
    let _jak_sub = jak.subscribe_rooms(Box::new(move |list| on_rooms(list.rooms)));
    jak.start_sync().await;
    wait_for(&mut jak_rooms, "the room after the restart", |rooms| {
        find(rooms, &room).map(|_| ())
    })
    .await;
    let (on_items, jak_items) = channel::<Vec<TimelineItem>>();
    let jak_timeline = jak.open_timeline(&room, on_items).await.unwrap();
    // The sync begun anew brings the room's newest event alone, Jak's own reaction, and says
    // "limited": the SDK lets go of what it held before it, as in
    // `encrypted_conversation_and_restore`, and a view asks for what came before.
    let both = |items: &[TimelineItem]| reaction(items, "anyone there?", "👋").is_some();
    assert!(
        paginate_until(&jak_timeline, &jak_items, both).await,
        "the message and its reaction after the restart: {:#?}",
        *jak_items.borrow()
    );

    // The start's own requests come in a quick row; the watch begins once both connections
    // have one waiting at the server. A server that never holds one is watched all the same.
    let settling = std::time::Instant::now();
    // Per connection: the request it has out, and since when that is seen unanswered.
    let mut out: [Option<(u64, std::time::Instant)>; 2] = [None, None];
    loop {
        let mut waiting = true;
        for (conn_id, out) in ["room-list", "encryption"].into_iter().zip(&mut out) {
            let last = syncs_of(&proxy, conn_id, restarted).await.pop();
            match last.filter(|last| last.ms.is_none()) {
                Some(last) => {
                    if out.is_none_or(|(id, _)| id != last.id) {
                        *out = Some((last.id, std::time::Instant::now()));
                    }
                    waiting &= out.is_some_and(|(_, seen)| seen.elapsed() > Duration::from_secs(2));
                }
                None => waiting = false,
            }
        }
        if waiting || settling.elapsed() > Duration::from_secs(15) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(250)).await;
    }
    let since = newest(&proxy).await;
    eprintln!(
        "{:>6} ms  both connections waiting at the server, or given up on that",
        settling.elapsed().as_millis()
    );

    tokio::time::sleep(IDLE).await;
    let mut noisy = Vec::new();
    for conn_id in ["room-list", "encryption"] {
        let syncs = syncs_of(&proxy, conn_id, since).await;
        let at_once = most_at_once_in_a_row(&syncs);
        eprintln!(
            "the {conn_id} connection asked {} times in {} s of nothing; at most {at_once} answered at once in a row",
            syncs.len(),
            IDLE.as_secs()
        );
        if syncs.len() > MOST_SYNCS_WHEN_IDLE || at_once > MOST_AT_ONCE_IN_A_ROW {
            let first: Vec<String> = syncs
                .iter()
                .take(10)
                .map(|s| match (s.status, s.ms) {
                    (Some(status), Some(ms)) => format!("{status} after {ms} ms"),
                    _ => format!("{} so far", s.state),
                })
                .collect();
            noisy.push(format!(
                "the {conn_id} connection asked {} times (at most {MOST_SYNCS_WHEN_IDLE} expected), \
                 {at_once} answered at once in a row (at most {MOST_AT_ONCE_IN_A_ROW}); the first: {}",
                syncs.len(),
                first.join(", ")
            ));
        }
    }
    assert!(
        noisy.is_empty(),
        "while nothing happened for {} s after the sync started again, the server did not hold \
         the long polls: {}",
        IDLE.as_secs(),
        noisy.join("; ")
    );
}

/// Sends a message as `token` over the raw API.
async fn api_say(lab: &str, token: &str, room_id: &str, text: &str) {
    let txn = format!(
        "say-{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    );
    let response = reqwest::Client::new()
        .put(format!(
            "{lab}/_matrix/client/v3/rooms/{room_id}/send/m.room.message/{txn}"
        ))
        .bearer_auth(token)
        .json(&serde_json::json!({ "msgtype": "m.text", "body": text }))
        .send()
        .await
        .expect("lab server reachable");
    assert!(
        response.status().is_success(),
        "send: {}",
        response.status()
    );
}

/// An account that the server's admin suspends, and later locks (Matrix v1.13 and v1.12;
/// `restricted.rs`). Suspended, its message is refused, the core says the account is
/// suspended, and what others would see is refused with words that say so; it still
/// reads. When the suspension is lifted the core finds that by itself, and the message goes
/// out when sent again. Locked, the core says so from the sync's refusal and keeps the
/// session: a start of the app meanwhile shows it locked from the first moment. When it
/// is unlocked the core finds that by itself, and everything goes on.
#[tokio::test(flavor = "multi_thread")]
#[allow(clippy::too_many_lines)]
async fn a_suspended_or_locked_account_is_told_so_and_goes_on_after() {
    let Some(lab) = lab_url() else { return };
    let dir = tempfile::tempdir().unwrap();
    let store = StoreConfig {
        base: dir.path().to_str().unwrap().to_owned(),
        key: None,
    };
    let run = common::run();
    let (ann_name, bob_name) = (format!("restricted{run}"), format!("talker{run}"));
    let ann_id = register(&lab, &ann_name, "ann-secret-1").await;
    register(&lab, &bob_name, "bob-secret-1").await;
    let bob = api_login(&lab, &bob_name, "bob-secret-1").await;
    let created: serde_json::Value = reqwest::Client::new()
        .post(format!("{lab}/_matrix/client/v3/createRoom"))
        .bearer_auth(&bob)
        .json(&serde_json::json!({ "name": "Restricted", "preset": "public_chat" }))
        .send()
        .await
        .expect("lab server reachable")
        .json()
        .await
        .expect("a JSON response");
    let room_id = created["room_id"].as_str().expect("a room ID").to_owned();

    let (ann, ann_list, mut ann_rooms) = syncing(&store, &lab, &ann_name, "ann-secret-1").await;
    let (on_state, mut ann_state) = channel::<AccountState>();
    let state_seen = ann.subscribe_account_state(on_state);
    ann.join_room(&room_id).await.unwrap();
    wait_for(&mut ann_rooms, "ann in the room", |rooms| {
        find(rooms, &room_id)
            .filter(|r| r.membership == Membership::Joined)
            .map(drop)
    })
    .await;
    let (on_items, mut ann_items) = channel::<Vec<TimelineItem>>();
    let ann_timeline = ann.open_timeline(&room_id, on_items).await.unwrap();
    ann_timeline.send_text("before").await.unwrap();
    wait_for(&mut ann_items, "ann's first message sent", |i| {
        is_sent(i, "before")
    })
    .await;

    // Suspended.
    if !lab_admin(&lab, "suspend", ann_id.as_str()).await {
        return;
    }
    assert_eq!(
        *ann_state.borrow(),
        AccountState::Usable,
        "nothing was refused yet"
    );
    ann_timeline.send_text("while suspended").await.unwrap();
    wait_for(&mut ann_state, "ann told she is suspended", |s| {
        (*s == AccountState::Suspended).then_some(())
    })
    .await;
    let (refused, said) = wait_for(&mut ann_items, "ann's refused message", |items| {
        items.iter().find_map(|i| match i {
            TimelineItem::Event {
                id,
                send_state: Some(SendState::Failed { message, .. }),
                ..
            } if text_of(i) == Some("while suspended") => Some((id.clone(), message.clone())),
            _ => None,
        })
    })
    .await;
    assert_eq!(
        said, "your account is suspended: you can read, but not send",
        "the refused message says why"
    );
    let profile = ann
        .set_display_name("Ann")
        .await
        .expect_err("a suspended account changes no profile");
    assert_eq!(
        profile.message(),
        "your account is suspended: you can read, but not send"
    );
    api_say(&lab, &bob, &room_id, "you can still read this").await;
    wait_for(&mut ann_items, "bob's message read while suspended", |i| {
        has_text(i, "you can still read this")
    })
    .await;
    assert!(lab_admin(&lab, "unsuspend", ann_id.as_str()).await);
    wait_for(&mut ann_state, "the suspension seen to be over", |s| {
        (*s == AccountState::Usable).then_some(())
    })
    .await;
    ann_timeline.retry(&refused).await.unwrap();
    wait_for(&mut ann_items, "the refused message sent again", |i| {
        is_sent(i, "while suspended")
    })
    .await;

    // Locked: the sync's next request is refused (Bob's message ends the one under way).
    assert!(lab_admin(&lab, "lock", ann_id.as_str()).await);
    api_say(&lab, &bob, &room_id, "something for ann's sync").await;
    wait_for(&mut ann_state, "ann told she is locked", |s| {
        matches!(s, AccountState::Locked { .. }).then_some(())
    })
    .await;
    assert_eq!(
        *ann_state.borrow(),
        AccountState::Locked { reason: None },
        "the server's words say only that the account is locked"
    );
    // The session is kept, and the next start knows at once.
    let session = ann.session().clone();
    drop(ann_timeline);
    drop(state_seen);
    drop(ann_list);
    // (Put away, so that nothing of it writes to the store once the app restored on it has
    // loaded from there: one app on a store at a time, docs/ARCHITECTURE.md.)
    ann.put_away().await.unwrap();
    drop(ann);
    let ann = App::restore(session, None).await.unwrap();
    assert!(
        matches!(ann.account_state(), AccountState::Locked { .. }),
        "the start shows the account locked from the first moment: {:?}",
        ann.account_state()
    );
    let (on_state, mut ann_state) = channel::<AccountState>();
    let _state_seen = ann.subscribe_account_state(on_state);
    ann.start_sync().await;
    // (Asked again at the start: still locked.)
    tokio::time::sleep(Duration::from_secs(1)).await;
    assert!(matches!(*ann_state.borrow(), AccountState::Locked { .. }));
    assert!(lab_admin(&lab, "unlock", ann_id.as_str()).await);
    wait_for(&mut ann_state, "the lock seen to be over", |s| {
        (*s == AccountState::Usable).then_some(())
    })
    .await;
    let (on_items, mut ann_items) = channel::<Vec<TimelineItem>>();
    let ann_timeline = ann.open_timeline(&room_id, on_items).await.unwrap();
    api_say(&lab, &bob, &room_id, "after the lock").await;
    wait_for_within_a_minute(&mut ann_items, "bob's message after the lock", |i| {
        has_text(i, "after the lock")
    })
    .await;
    ann_timeline.send_text("back again").await.unwrap();
    wait_for(&mut ann_items, "ann's message after the lock", |i| {
        is_sent(i, "back again")
    })
    .await;
    ann.logout().await.unwrap();
}

/// [`wait_for`] for what the sync brings after it was refused for a while: in offline mode
/// the SDK starts it again up to a minute apart once it keeps failing.
async fn wait_for_within_a_minute<T: Clone + std::fmt::Debug, R>(
    rx: &mut watch::Receiver<T>,
    what: &str,
    check: impl FnMut(&T) -> Option<R>,
) -> R {
    common::wait_within(Duration::from_secs(75), rx, what, check).await
}

/// A regular invitee can answer a stable caller in a room that reserves legacy
/// membership state for moderators. Both active calls must list both devices.
#[tokio::test(flavor = "multi_thread")]
#[allow(clippy::too_many_lines)] // one story, told in order
async fn an_invitee_can_answer_a_modern_ring_without_state_write_permission() {
    use futures_util::StreamExt;
    use smaltino_core::CallUpdate;
    use vermiculatum::{Slot, call::Event, notification::Kind};

    let Some(lab) = lab_url() else { return };
    for flag in ["org.matrix.msc4143.stable", "org.matrix.msc4195.stable"] {
        if !common::advertises(&lab, flag).await {
            eprintln!("SKIPPED: server does not advertise {flag}");
            return;
        }
    }
    if !common::has_sticky_events(&lab).await {
        eprintln!("SKIPPED: this homeserver has no sticky events");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let store = StoreConfig {
        base: dir.path().to_str().unwrap().to_owned(),
        key: None,
    };
    let (writer, invitee, _sub, _rooms) = Box::pin(writer_and_reader(
        &lab,
        (&store, &store),
        ("stablecaller", "stableanswerer"),
        "Normal invitee answers",
        false,
    ))
    .await;
    let room = writer
        .app
        .client()
        .get_room(&matrix_sdk::ruma::RoomId::parse(&writer.room).unwrap())
        .unwrap();
    configure_call_memberships(&lab, &writer, 50, 0, true).await;
    let (on_rings, mut rings) = collecting::<Vec<smaltino_core::Ring>>();
    let _ringer = invitee.subscribe_rings(on_rings);
    let mut config = vermiculatum_matrix_sdk::default_config(&room)
        .await
        .unwrap();
    config.membership = vermiculatum::Format::Sticky;
    config.sticky_event_type = vermiculatum_matrix_sdk::StickyEventType::Stable;
    config.notify = Some(Kind::Ring);
    let mut caller = vermiculatum_matrix_sdk::join(&room, Slot::room_call(), Some(config))
        .await
        .unwrap();
    let ring = wait_for(&mut rings, "incoming ring", |updates| {
        updates
            .last()?
            .iter()
            .find(|r| r.rings && r.caller.user_id == writer.id.as_str())
            .cloned()
    })
    .await;
    invitee
        .dismiss_ring_event(&writer.room, &ring.event_id)
        .unwrap();
    let (on_call, mut updates) = collecting::<CallUpdate>();
    let answer = invitee.join_call(&writer.room, on_call).await.unwrap();
    wait_for(
        &mut updates,
        "both participants on the answering device",
        |updates| {
            updates
                .iter()
                .rev()
                .find_map(|update| match update {
                    CallUpdate::Members { members, .. } => Some(members),
                    _ => None,
                })
                .filter(|members| {
                    members
                        .iter()
                        .any(|m| m.own && m.user_id == invitee.user_id())
                        && members
                            .iter()
                            .any(|m| !m.own && m.user_id == writer.id.as_str())
                })
                .map(|_| ())
        },
    )
    .await;
    tokio::time::timeout(TIMEOUT, async {
        while let Some(event) = caller.events().next().await {
            if let Event::Members(members) = event
                && members.iter().any(|m| m.user_id == invitee.user_id())
                && members.iter().any(|m| m.user_id == writer.id.as_str())
            {
                return;
            }
        }
        panic!("caller left before seeing the answering device");
    })
    .await
    .expect("both participants on the calling device");
    assert!(
        room.sticky_events()
            .live()
            .iter()
            .any(|event| event.key.event_type.to_string() == "m.rtc.member"
                && event.key.sender.as_str() == invitee.user_id()),
        "the invitee's membership on the wire is stable"
    );
    answer.leave();
    caller.leave().await.unwrap();
}

/// The accepted MSC4143 names no device in a membership, only `member.id`. A caller who
/// rings from such a stable membership, where room state is reserved for moderators, is
/// answered in the stable format all the same, and is seen in the active call.
#[tokio::test(flavor = "multi_thread")]
#[allow(clippy::too_many_lines)] // one story, told in order
async fn an_invitee_answers_a_stable_caller_whose_membership_names_no_device() {
    use smaltino_core::CallUpdate;

    let Some(lab) = lab_url() else { return };
    for flag in ["org.matrix.msc4143.stable", "org.matrix.msc4195.stable"] {
        if !common::advertises(&lab, flag).await {
            eprintln!("SKIPPED: server does not advertise {flag}");
            return;
        }
    }
    if !common::has_sticky_events(&lab).await {
        eprintln!("SKIPPED: this homeserver has no sticky events");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let store = StoreConfig {
        base: dir.path().to_str().unwrap().to_owned(),
        key: None,
    };
    let (writer, invitee, _sub, _rooms) = Box::pin(writer_and_reader(
        &lab,
        (&store, &store),
        ("devicelesscaller", "devicelessanswerer"),
        "No device named",
        false,
    ))
    .await;
    configure_call_memberships(&lab, &writer, 50, 0, true).await;
    let (on_rings, mut rings) = collecting::<Vec<smaltino_core::Ring>>();
    let _ringer = invitee.subscribe_rings(on_rings);
    let http = reqwest::Client::new();
    let send = |kind: &str, content: serde_json::Value, sticky: bool| {
        let url = format!(
            "{lab}/_matrix/client/v3/rooms/{}/send/{kind}/{}{}",
            writer.room,
            vermiculatum::sticky::new_member_id(),
            if sticky {
                "?sticky_duration_ms=60000"
            } else {
                ""
            }
        );
        let request = http.put(url).bearer_auth(token(&writer.app)).json(&content);
        async move {
            let answer: serde_json::Value = request
                .send()
                .await
                .unwrap()
                .error_for_status()
                .unwrap()
                .json()
                .await
                .unwrap();
            answer["event_id"].as_str().unwrap().to_owned()
        }
    };
    // The caller's join as the accepted MSC4143 writes it: a member id, no device.
    let member = vermiculatum::sticky::new_member_id();
    let join = send(
        vermiculatum::sticky::STABLE_EVENT_TYPE,
        serde_json::json!({
            "slot_id": "m.call#room",
            "member": { "id": member, "membership": "join" },
            "application": { "type": "m.call" },
            "transports": { "published": [], "can_subscribe": ["m.livekit"] },
            "sticky_key": member,
        }),
        true,
    )
    .await;
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis();
    send(
        vermiculatum::notification::EVENT_TYPE,
        serde_json::json!({
            "slot_id": "m.call#room",
            "m.mentions": { "room": true },
            "notification_type": "ring",
            "sender_ts": u64::try_from(now).unwrap(),
            "lifetime": 60_000,
            "m.relates_to": { "rel_type": "m.reference", "event_id": join },
        }),
        false,
    )
    .await;
    let ring = wait_for(&mut rings, "incoming ring", |updates| {
        updates
            .last()?
            .iter()
            .find(|r| r.rings && r.caller.user_id == writer.id.as_str())
            .cloned()
    })
    .await;
    invitee
        .dismiss_ring_event(&writer.room, &ring.event_id)
        .unwrap();
    let (on_call, mut updates) = collecting::<CallUpdate>();
    let answer = invitee.join_call(&writer.room, on_call).await.unwrap();
    wait_for(
        &mut updates,
        "the caller and the answering device in the active call",
        |updates| {
            if let Some(CallUpdate::Ended { problem }) = updates.last() {
                panic!("the answer ended: {problem:?}");
            }
            updates
                .iter()
                .rev()
                .find_map(|update| match update {
                    CallUpdate::Members { members, .. } => Some(members),
                    _ => None,
                })
                .filter(|members| {
                    members
                        .iter()
                        .any(|m| m.own && m.user_id == invitee.user_id())
                        && members
                            .iter()
                            .any(|m| !m.own && m.user_id == writer.id.as_str())
                })
                .map(|_| ())
        },
    )
    .await;
    let room = writer
        .app
        .client()
        .get_room(&matrix_sdk::ruma::RoomId::parse(&writer.room).unwrap())
        .unwrap();
    let answered_stably = || {
        room.sticky_events().live().iter().any(|event| {
            event.key.event_type.to_string() == vermiculatum::sticky::STABLE_EVENT_TYPE
                && event.key.sender.as_str() == invitee.user_id()
        })
    };
    tokio::time::timeout(TIMEOUT, async {
        while !answered_stably() {
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    })
    .await
    .expect("the invitee's membership on the wire is stable");
    answer.leave();
    send(
        vermiculatum::sticky::STABLE_EVENT_TYPE,
        serde_json::json!({
            "slot_id": "m.call#room",
            "member": { "id": member, "membership": "leave" },
            "sticky_key": member,
        }),
        true,
    )
    .await;
}

/// A caller in the existing format, a call.member state event and the unstable ring that
/// references it (as Element X 26.11 with Element Call 0.28 calls), rings an ordinary member
/// of a room that reserves call.member state for moderators. That member may not answer in
/// the caller's format, and the ring references no stable membership: it answers in the
/// stable sticky one (`m.rtc.member`), which the room carries, rather than in state the
/// homeserver refuses. Both are in the call, each seen by the other, and the answerer gets
/// into the SFU and to the caller's media there.
#[tokio::test(flavor = "multi_thread")]
#[allow(clippy::too_many_lines)] // one story, told in order
async fn an_invitee_answers_a_legacy_caller_stably_where_call_state_is_restricted() {
    use futures_util::StreamExt;
    use matrix_sdk::ruma::serde::{Base64, base64::UrlSafe};
    use smaltino_core::CallUpdate;
    use vermiculatum::{Format, Slot, call::Event, notification::Kind, sticky};

    let Some(lab) = lab_url() else { return };
    for flag in ["org.matrix.msc4143.stable", "org.matrix.msc4195.stable"] {
        if !common::advertises(&lab, flag).await {
            eprintln!("SKIPPED: server does not advertise {flag}");
            return;
        }
    }
    if !common::has_sticky_events(&lab).await {
        eprintln!("SKIPPED: this homeserver has no sticky events");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let store = StoreConfig {
        base: dir.path().to_str().unwrap().to_owned(),
        key: None,
    };
    let (writer, invitee, _sub, _rooms) = Box::pin(writer_and_reader(
        &lab,
        (&store, &store),
        ("legacyringer", "legacyringanswerer"),
        "Legacy caller, restricted answerer",
        false,
    ))
    .await;
    if !common::offers_calls(&writer.app).await {
        eprintln!("SKIPPED: this homeserver offers no calls");
        return;
    }
    let room = writer
        .app
        .client()
        .get_room(&matrix_sdk::ruma::RoomId::parse(&writer.room).unwrap())
        .unwrap();
    // The writer made the room and may still write call.member state; the invitee may not.
    configure_call_memberships(&lab, &writer, 50, 0, true).await;
    let (on_rings, mut rings) = collecting::<Vec<smaltino_core::Ring>>();
    let _ringer = invitee.subscribe_rings(on_rings);
    let mut config = vermiculatum_matrix_sdk::default_config(&room)
        .await
        .unwrap();
    assert!(
        matches!(config.membership, Format::RoomState),
        "the caller calls in room state"
    );
    config.notify = Some(Kind::Ring);
    let mut caller = vermiculatum_matrix_sdk::join(&room, Slot::room_call(), Some(config))
        .await
        .unwrap();
    let ring = wait_for(&mut rings, "the legacy ring", |updates| {
        updates
            .last()?
            .iter()
            .find(|r| r.rings && r.caller.user_id == writer.id.as_str())
            .cloned()
    })
    .await;
    invitee
        .dismiss_ring_event(&writer.room, &ring.event_id)
        .unwrap();
    let (on_call, mut updates) = collecting::<CallUpdate>();
    let answer = invitee.join_call(&writer.room, on_call).await.unwrap();
    let callers = wait_for(
        &mut updates,
        "the caller and the answering device in the active call",
        |updates| {
            if let Some(CallUpdate::Ended { problem }) = updates.last() {
                panic!("the answer ended: {problem:?}");
            }
            let members = updates.iter().rev().find_map(|update| match update {
                CallUpdate::Members { members, .. } => Some(members),
                _ => None,
            })?;
            members
                .iter()
                .any(|m| m.own && m.user_id == invitee.user_id())
                .then(|| {
                    members
                        .iter()
                        .find(|m| !m.own && m.user_id == writer.id.as_str())
                        .cloned()
                })
                .flatten()
        },
    )
    .await;
    let seen_by_caller = tokio::time::timeout(TIMEOUT, async {
        while let Some(event) = caller.events().next().await {
            if let Event::Members(members) = event
                && members.iter().any(|m| m.user_id == writer.id.as_str())
                && let Some(them) = members.iter().find(|m| m.user_id == invitee.user_id())
            {
                return them.clone();
            }
        }
        panic!("the caller left before seeing the answering device");
    })
    .await
    .expect("both in the call on the calling device");
    assert_eq!(seen_by_caller.format, Format::Sticky, "{seen_by_caller:?}");
    assert_eq!(
        seen_by_caller.event_type,
        sticky::STABLE_EVENT_TYPE,
        "{seen_by_caller:?}"
    );

    // On the SFU: the answerer gets in, and to where the caller publishes.
    let video_room = |jwt: &str| {
        let claims = jwt.split('.').nth(1).expect("a token");
        let claims: serde_json::Value =
            serde_json::from_slice(Base64::<UrlSafe>::parse(claims).unwrap().as_bytes()).unwrap();
        claims["video"]["room"].clone()
    };
    let theirs = caller
        .own_sfu()
        .await
        .expect("the caller gets into the SFU");
    answer
        .own_sfu()
        .await
        .expect("the answerer gets into the SFU");
    let there = answer
        .sfu_of(&callers.member_id)
        .await
        .expect("the caller's SFU")
        .expect("an SFU the answerer can get into");
    assert_eq!(there.url, theirs.url);
    assert_eq!(video_room(&there.token), video_room(&theirs.jwt));

    // On the wire: the caller in state, the answerer in a stable sticky membership alone.
    let in_state = vermiculatum_matrix_sdk::member_events(&room).await.unwrap();
    assert!(
        in_state
            .iter()
            .any(|e| e.sender == writer.id.as_str() && e.content["application"] == "m.call"),
        "the caller is in the call by room state"
    );
    assert!(
        !in_state
            .iter()
            .any(|e| e.sender == invitee.user_id() && e.content["application"] == "m.call"),
        "the answerer is not in the call by room state"
    );
    let answered_stably = || {
        room.sticky_events().live().iter().any(|event| {
            event.key.event_type.to_string() == sticky::STABLE_EVENT_TYPE
                && event.key.sender.as_str() == invitee.user_id()
        })
    };
    tokio::time::timeout(TIMEOUT, async {
        while !answered_stably() {
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    })
    .await
    .expect("the answerer's membership on the wire is stable");
    answer.leave();
    caller.leave().await.unwrap();
}

/// A stable-only caller is visible in the list until their sticky leave arrives.
#[tokio::test(flavor = "multi_thread")]
async fn a_stable_room_call_membership_reaches_the_room_list() {
    let Some(lab) = lab_url() else { return };
    if !common::advertises(&lab, "org.matrix.msc4143.stable").await {
        eprintln!("SKIPPED: this homeserver does not advertise stable MatrixRTC");
        return;
    }
    // (The lab Synapse advertises stable MatrixRTC with sticky events off.)
    if !common::has_sticky_events(&lab).await {
        eprintln!("SKIPPED: this homeserver has no sticky events");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let store = StoreConfig {
        base: dir.path().to_str().unwrap().to_owned(),
        key: None,
    };
    let (writer, _reader, _sub, mut rooms) = Box::pin(writer_and_reader(
        &lab,
        (&store, &store),
        ("rosterwriter", "rosterreader"),
        "Room call",
        false,
    ))
    .await;
    let device = writer.app.session().matrix.meta.device_id.to_string();
    let slot = vermiculatum::Slot::room_call();
    let member = vermiculatum::sticky::new_member_id();
    let join = vermiculatum::sticky::join_content(
        writer.id.as_str(),
        &device,
        &member,
        &slot,
        &[],
        Some("m.audio"),
    );
    let leave = vermiculatum::sticky::leave_content(&slot, &member);
    for (mut content, joined, action) in [(join, true, "join"), (leave, false, "leave")] {
        content["sticky_key"] = serde_json::json!(member);
        content
            .as_object_mut()
            .unwrap()
            .remove("msc4354_sticky_key");
        content["slot_id"] = serde_json::json!("m.call#room");
        let answer = reqwest::Client::new()
            .put(format!("{lab}/_matrix/client/v3/rooms/{}/send/m.rtc.member/{action}-{member}?sticky_duration_ms=60000",writer.room))
            .bearer_auth(token(&writer.app))
            .json(&content).send().await.unwrap();
        assert!(answer.status().is_success(), "{}", answer.status());
        wait_for(&mut rooms, action, |list| {
            find(list, &writer.room)
                .filter(|r| r.in_call.iter().any(|p| p.user_id == writer.id.as_str()) == joined)
                .map(|_| ())
        })
        .await;
    }
}

/// One participant sends stable sticky events, the other enters through the
/// public app API. Both must see each other in their active call.
#[allow(clippy::too_many_lines)] // one story, told in order
async fn mixed_call_members(modern_first: bool) {
    use futures_util::StreamExt;
    use smaltino_core::{CallStatus, CallUpdate};
    use vermiculatum::{Slot, call::Event, notification::Kind, upkeep::Status};
    let Some(lab) = lab_url() else { return };
    if !common::advertises(&lab, "org.matrix.msc4143.stable").await {
        eprintln!("SKIPPED: this homeserver does not advertise stable MatrixRTC");
        return;
    }
    // (The lab Synapse advertises stable MatrixRTC with sticky events off.)
    if !common::has_sticky_events(&lab).await {
        eprintln!("SKIPPED: this homeserver has no sticky events");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let store = StoreConfig {
        base: dir.path().to_str().unwrap().to_owned(),
        key: None,
    };
    let names = if modern_first {
        ("rtcfirstmodern", "rtcnextapp")
    } else {
        ("rtcnextmodern", "rtcfirstapp")
    };
    let (writer, app, _sub, rooms) = Box::pin(writer_and_reader(
        &lab,
        (&store, &store),
        names,
        "Mixed room call",
        false,
    ))
    .await;
    if !common::offers_calls(&writer.app).await {
        eprintln!("SKIPPED: this homeserver offers no calls");
        return;
    }
    reqwest::Client::new()
        .put(format!(
            "{lab}/_matrix/client/v3/rooms/{}/state/m.rtc.slot/m.call%23room",
            writer.room
        ))
        .bearer_auth(token(&writer.app))
        .json(&serde_json::json!({"status":"open", "application":{"type":"m.call"}}))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap();
    let room = writer
        .app
        .client()
        .get_room(&matrix_sdk::ruma::RoomId::parse(&writer.room).unwrap())
        .unwrap();
    let app_id = app.user_id();
    let peer_id = writer.id.as_str();
    let begin_modern = async || {
        let mut config = vermiculatum_matrix_sdk::default_config(&room)
            .await
            .unwrap();
        config.membership = vermiculatum::Format::Sticky;
        config.sticky_event_type = vermiculatum_matrix_sdk::StickyEventType::Stable;
        config.notify = modern_first.then_some(Kind::Ring);
        vermiculatum_matrix_sdk::join(&room, Slot::room_call(), Some(config))
            .await
            .unwrap()
    };
    let (on_rings, mut rings) = channel::<Vec<smaltino_core::Ring>>();
    let _ring_subscription = app.subscribe_rings(on_rings);
    let caller = if modern_first {
        let mut session = begin_modern().await;
        tokio::time::timeout(TIMEOUT, async {
            while let Some(event) = session.events().next().await {
                if matches!(event, Event::Status(Status::Joined)) {
                    return;
                }
            }
            panic!("modern caller left before joining");
        })
        .await
        .expect("modern caller joined");
        let ringing = wait_for(&mut rings, "modern caller ringing", |list| {
            list.iter()
                .find(|r| r.room_id == writer.room && r.caller.user_id == peer_id && r.rings)
                .cloned()
        })
        .await;
        tokio::time::sleep(Duration::from_secs(16)).await;
        let has_caller = find(&rooms.borrow(), &writer.room)
            .is_some_and(|room| room.in_call.iter().any(|p| p.user_id == peer_id));
        let can_answer = rings
            .borrow()
            .iter()
            .any(|r| r.event_id == ringing.event_id);
        eprintln!(
            "modern ring after 16 s: caller in room list={has_caller}, same ring answerable={can_answer}"
        );
        assert!(
            has_caller && can_answer,
            "modern caller should remain answerable"
        );
        Some(session)
    } else {
        None
    };
    let (updates, mut heard) = collecting::<CallUpdate>();
    let ordinary = app.join_call(&writer.room, updates).await.unwrap();
    wait_for(&mut heard, "ordinary participant joined", |all| {
        all.iter()
            .any(|update| {
                matches!(
                    update,
                    CallUpdate::Status {
                        status: CallStatus::Joined
                    }
                )
            })
            .then_some(())
    })
    .await;
    let mut modern = match caller {
        Some(session) => session,
        None => begin_modern().await,
    };
    wait_for(
        &mut heard,
        "ordinary participant sees both members in the active call",
        |all| {
            all.iter()
                .rev()
                .find_map(|update| match update {
                    CallUpdate::Members { members, .. } => Some(members),
                    _ => None,
                })
                .filter(|members| {
                    members.iter().any(|m| m.user_id == app_id && m.own)
                        && members.iter().any(|m| m.user_id == peer_id && !m.own)
                })
                .map(|_| ())
        },
    )
    .await;
    tokio::time::timeout(TIMEOUT, async {
        while let Some(event) = modern.events().next().await {
            if let Event::Members(members) = event
                && members.iter().any(|m| m.user_id == app_id)
                && members.iter().any(|m| m.user_id == peer_id)
            {
                return;
            }
        }
        panic!("modern participant left before seeing both members");
    })
    .await
    .expect("modern participant sees the ordinary participant");
    ordinary.leave();
}

#[tokio::test(flavor = "multi_thread")]
async fn an_answering_app_sees_the_modern_caller_in_the_active_call() {
    Box::pin(mixed_call_members(true)).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_calling_app_sees_the_modern_answerer_in_the_active_call() {
    Box::pin(mixed_call_members(false)).await;
}

/// Two of smaltino's devices in a call whose memberships are stable sticky events
/// (`m.rtc.member`, MSC4143), in an encrypted room, hand each other their media keys under
/// the stable name, `m.rtc.encryption_key`, and not under the older
/// `io.element.call.encryption_keys`: a member by the stable name reads keys by that name, as
/// matrix-js-sdk does since 45.3 and Element Call 0.30 with it. (vermiculatum since 836f8c7;
/// before, the key went in the older form alone, which those clients do not read from such a
/// member.) Each takes the other's key for the identity the other has on the SFU, with the
/// bytes the other encrypts with now: they hear each other.
#[tokio::test(flavor = "multi_thread")]
#[allow(clippy::too_many_lines)] // one story, told in order
async fn two_stable_members_hand_each_other_keys_by_the_stable_name() {
    use std::sync::{Arc, Mutex};

    use futures_util::StreamExt;
    use matrix_sdk::{
        deserialized_responses::EncryptionInfo,
        ruma::{
            events::AnyToDeviceEvent,
            serde::{
                Base64,
                base64::{Standard, UrlSafe},
            },
        },
    };
    use vermiculatum::{Format, Slot, call::Event, keys, sticky, upkeep::Status};

    /// The to-device messages a device took in: type, sender, whether they came encrypted
    /// with Olm, and content.
    type ToDevice = Arc<Mutex<Vec<(String, String, bool, serde_json::Value)>>>;

    /// One of the two in the call, and everything its call told it so far.
    struct InCall {
        who: &'static str,
        user_id: String,
        device_id: String,
        call: vermiculatum_matrix_sdk::Call,
        told: Vec<Event>,
    }

    impl InCall {
        /// Takes in what the call tells for the next `span`.
        async fn listen(&mut self, span: Duration) {
            let until = tokio::time::Instant::now() + span;
            while let Ok(next) = tokio::time::timeout_at(until, self.call.events().next()).await {
                match next {
                    Some(Event::Status(Status::Failed(kind))) => {
                        panic!("{}'s call failed: {kind:?}", self.who)
                    }
                    Some(event) => self.told.push(event),
                    None => panic!("{}'s call ended", self.who),
                }
            }
        }

        /// The members as the call told them last.
        fn members(&self) -> &[vermiculatum::Member] {
            self.told
                .iter()
                .rev()
                .find_map(|event| match event {
                    Event::Members(members) => Some(members.as_slice()),
                    _ => None,
                })
                .unwrap_or_default()
        }

        /// The key this device encrypts its media with now.
        fn own_key(&self) -> Option<&vermiculatum::keys::MediaKey> {
            self.told.iter().rev().find_map(|event| match event {
                Event::Key(key) if key.own => Some(key),
                _ => None,
            })
        }

        /// The latest key of `other`'s that this device was given.
        fn key_of(&self, other: &Self) -> Option<&vermiculatum::keys::MediaKey> {
            self.told.iter().rev().find_map(|event| match event {
                Event::Key(key) if !key.own && key.user_id == other.user_id => Some(key),
                _ => None,
            })
        }

        /// Whether this device holds the key that `other` encrypts with now.
        fn holds_key_of(&self, other: &Self) -> bool {
            other.own_key().is_some_and(|own| {
                self.told.iter().any(|event| {
                    matches!(event, Event::Key(key)
                        if !key.own && key.user_id == other.user_id
                            && key.index == own.index && key.key == own.key)
                })
            })
        }
    }

    let Some(lab) = lab_url() else { return };
    if !common::advertises(&lab, "org.matrix.msc4143.stable").await {
        eprintln!("SKIPPED: this homeserver does not advertise stable MatrixRTC");
        return;
    }
    // (The lab Synapse advertises stable MatrixRTC with sticky events off.)
    if !common::has_sticky_events(&lab).await {
        eprintln!("SKIPPED: this homeserver has no sticky events");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let store = StoreConfig {
        base: dir.path().to_str().unwrap().to_owned(),
        key: None,
    };
    let run = common::run();
    let (xena_name, yuri_name) = (format!("stablekeyxena{run}"), format!("stablekeyyuri{run}"));
    let xena_id = register(&lab, &xena_name, "xena-secret-1").await;
    let yuri_id = register(&lab, &yuri_name, "yuri-secret-1").await;
    let (xena_app, _xena_sub, mut xena_rooms) =
        syncing(&store, &lab, &xena_name, "xena-secret-1").await;
    let (yuri_app, _yuri_sub, mut yuri_rooms) =
        syncing(&store, &lab, &yuri_name, "yuri-secret-1").await;
    if !common::offers_calls(&xena_app).await {
        eprintln!("SKIPPED: this homeserver offers no calls");
        return;
    }
    let room_id = xena_app
        .create_room(Some("Cobalt"), &[yuri_id.to_string()], true, None)
        .await
        .unwrap();
    wait_for(&mut yuri_rooms, "the invitation at yuri", |rooms| {
        find(rooms, &room_id).map(|_| ())
    })
    .await;
    yuri_app.join_room(&room_id).await.unwrap();
    wait_for(&mut yuri_rooms, "the encrypted room at yuri", |rooms| {
        find(rooms, &room_id)
            .filter(|r| r.membership == Membership::Joined && r.is_encrypted)
            .map(|_| ())
    })
    .await;
    wait_for(&mut xena_rooms, "yuri in the room, at xena", |rooms| {
        find(rooms, &room_id)
            .filter(|r| r.member_count == 2)
            .map(|_| ())
    })
    .await;
    // A room whose calls go by stable sticky memberships: its slot is open, for media
    // encrypted with a key per member.
    reqwest::Client::new()
        .put(format!(
            "{lab}/_matrix/client/v3/rooms/{room_id}/state/{}/m.call%23room",
            vermiculatum::STABLE_SLOT_EVENT_TYPE
        ))
        .bearer_auth(token(&xena_app))
        .json(&serde_json::json!({
            "status": "open",
            "application": { "type": "m.call" },
            "encryption": { "type": vermiculatum::PER_MEMBER_ENCRYPTION },
        }))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap();

    // Every to-device message that reaches either device, from before there is a call.
    let to_device = |app: &App| {
        let seen = ToDevice::default();
        let handle = app.client().add_event_handler({
            let seen = seen.clone();
            move |raw: Raw<AnyToDeviceEvent>, info: Option<EncryptionInfo>| {
                let seen = seen.clone();
                async move {
                    let event: serde_json::Value =
                        raw.deserialize_as_unchecked().unwrap_or_default();
                    seen.lock().unwrap().push((
                        event["type"].as_str().unwrap_or_default().to_owned(),
                        event["sender"].as_str().unwrap_or_default().to_owned(),
                        info.is_some(),
                        event["content"].clone(),
                    ));
                }
            }
        });
        (seen, app.client().event_handler_drop_guard(handle))
    };
    let (at_xena, _xena_guard) = to_device(&xena_app);
    let (at_yuri, _yuri_guard) = to_device(&yuri_app);

    let join = async |app: &App, who: &'static str| {
        let room = app
            .client()
            .get_room(<&matrix_sdk::ruma::RoomId>::try_from(room_id.as_str()).unwrap())
            .expect("the room");
        let mut config = vermiculatum_matrix_sdk::default_config(&room)
            .await
            .unwrap();
        assert!(config.keys.is_some(), "an encrypted room's call");
        config.membership = Format::Sticky;
        config.sticky_event_type = vermiculatum_matrix_sdk::StickyEventType::Stable;
        let call = vermiculatum_matrix_sdk::join(&room, Slot::room_call(), Some(config))
            .await
            .unwrap_or_else(|e| panic!("{who} could not join the call: {e}"));
        InCall {
            who,
            user_id: app.user_id().to_owned(),
            device_id: app.session().matrix.meta.device_id.to_string(),
            call,
            told: Vec::new(),
        }
    };
    let mut xena = join(&xena_app, "xena").await;
    assert_eq!(xena.user_id, xena_id.as_str());
    let started = std::time::Instant::now();
    while !(xena.told.contains(&Event::Status(Status::Joined))
        && xena.members().iter().any(|m| m.user_id == xena.user_id))
    {
        assert!(
            started.elapsed() < TIMEOUT,
            "xena in her call: {:?}",
            xena.told
        );
        xena.listen(Duration::from_millis(200)).await;
    }
    let mut yuri = join(&yuri_app, "yuri").await;
    assert_eq!(yuri.user_id, yuri_id.as_str());

    // Both see both, each by a stable sticky membership.
    let started = std::time::Instant::now();
    while xena.members().len() != 2 || yuri.members().len() != 2 {
        assert!(
            started.elapsed() < TIMEOUT,
            "both in the call: at xena {:?}, at yuri {:?}",
            xena.members(),
            yuri.members()
        );
        xena.listen(Duration::from_millis(200)).await;
        yuri.listen(Duration::from_millis(200)).await;
    }
    for at in [&xena, &yuri] {
        for of in [&xena, &yuri] {
            let member = at
                .members()
                .iter()
                .find(|m| m.user_id == of.user_id)
                .unwrap_or_else(|| panic!("{} at {}", of.who, at.who));
            assert_eq!(member.format, Format::Sticky, "{member:?}");
            assert_eq!(member.event_type, sticky::STABLE_EVENT_TYPE, "{member:?}");
            assert_eq!(member.member_id, of.call.member_id(), "{member:?}");
            assert_eq!(member.device_id, of.device_id, "{member:?}");
        }
    }

    // Each comes to hold the key the other encrypts with now, and still does a moment later.
    let started = std::time::Instant::now();
    while !(xena.holds_key_of(&yuri) && yuri.holds_key_of(&xena)) {
        assert!(
            started.elapsed() < TIMEOUT,
            "each other's keys: xena's own {:?}, yuri's at xena {:?}; yuri's own {:?}, xena's at \
             yuri {:?}",
            xena.own_key(),
            xena.key_of(&yuri),
            yuri.own_key(),
            yuri.key_of(&xena)
        );
        xena.listen(Duration::from_millis(200)).await;
        yuri.listen(Duration::from_millis(200)).await;
    }
    xena.listen(Duration::from_secs(2)).await;
    yuri.listen(Duration::from_secs(2)).await;
    assert!(xena.holds_key_of(&yuri) && yuri.holds_key_of(&xena));

    // For the identity the other has on the SFU, which both get into at the same address.
    let identity = |jwt: &str| {
        let claims = jwt.split('.').nth(1).expect("a token");
        let claims: serde_json::Value =
            serde_json::from_slice(Base64::<UrlSafe>::parse(claims).unwrap().as_bytes()).unwrap();
        claims["sub"].as_str().expect("an identity").to_owned()
    };
    for (at, other) in [(&xena, &yuri), (&yuri, &xena)] {
        let theirs = other.call.own_sfu().await.expect("a way into the SFU");
        let key = at.key_of(other).unwrap();
        assert!(
            key.livekit_identities.contains(&identity(&theirs.jwt)),
            "{}'s key at {}: {key:?}, but on the SFU {} is {}",
            other.who,
            at.who,
            other.who,
            identity(&theirs.jwt)
        );
        let member = at
            .members()
            .iter()
            .find(|m| m.user_id == other.user_id)
            .unwrap();
        let there = at.call.sfu_of(member).await.unwrap().expect("their SFU");
        assert_eq!(there.url, theirs.url);
    }

    // On the wire: the stable name alone, encrypted, as MSC4143 and matrix-js-sdk have it.
    for (at, seen, other) in [(&xena, &at_xena, &yuri), (&yuri, &at_yuri, &xena)] {
        let seen = seen.lock().unwrap();
        let of = |kind: &str| {
            seen.iter()
                .filter(|(t, sender, _, _)| t == kind && *sender == other.user_id)
                .collect::<Vec<_>>()
        };
        let stable = of(keys::STABLE_EVENT_TYPE);
        assert!(
            !stable.is_empty(),
            "no {} from {} at {}",
            keys::STABLE_EVENT_TYPE,
            other.who,
            at.who
        );
        assert!(
            of(keys::EVENT_TYPE).is_empty(),
            "{} sent {} the older kind as well",
            other.who,
            at.who
        );
        for (_, _, encrypted, content) in &stable {
            assert!(*encrypted, "a key in the clear: {content}");
            assert_eq!(content["room_id"], room_id.as_str(), "{content}");
            assert_eq!(content["member_id"], other.call.member_id(), "{content}");
            assert_eq!(
                content["member"]["claimed_device_id"],
                other.device_id.as_str(),
                "{content}"
            );
            let key = content["media_key"]["key"].as_str().unwrap();
            assert!(!key.ends_with('='), "padded: {content}");
        }
        let own = other.own_key().unwrap();
        let carried = stable.iter().any(|(_, _, _, content)| {
            content["media_key"]["index"] == own.index
                && content["media_key"]["key"]
                    .as_str()
                    .and_then(|key| Base64::<Standard>::parse(key).ok())
                    .is_some_and(|key| key.as_bytes() == own.key.as_slice())
        });
        assert!(
            carried,
            "none of {}'s {} at {} carries the key it encrypts with",
            other.who,
            keys::STABLE_EVENT_TYPE,
            at.who
        );
    }

    yuri.call.leave().await.expect("yuri leaves");
    xena.call.leave().await.expect("xena leaves");
}

#[derive(Copy, Clone, PartialEq, Eq)]
enum OutgoingCallPermission {
    Both,
    OnlySticky,
    Neither,
    ClosedSlot,
}

async fn configure_call_memberships(
    lab: &str,
    writer: &Writer,
    legacy_level: u32,
    sticky_level: u32,
    slot_open: bool,
) {
    let state = format!("{lab}/_matrix/client/v3/rooms/{}/state", writer.room);
    let access = token(&writer.app);
    let http = reqwest::Client::new();
    let permissions = format!("{state}/m.room.power_levels/");
    let mut levels: serde_json::Value = http
        .get(&permissions)
        .bearer_auth(&access)
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    levels["events"][vermiculatum::room_state::EVENT_TYPE] = legacy_level.into();
    levels["events"][vermiculatum::sticky::STABLE_EVENT_TYPE] = sticky_level.into();
    http.put(&permissions)
        .bearer_auth(&access)
        .json(&levels)
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap();
    http.put(format!("{state}/m.rtc.slot/m.call%23room"))
        .bearer_auth(&access)
        .json(&serde_json::json!({"status":if slot_open {"open"} else {"closed"}, "application":{"type":"m.call"}}))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap();
}

async fn outgoing_call_with_levels(policy: OutgoingCallPermission) {
    use smaltino_core::{CallStatus, CallUpdate, Ring};
    let Some(lab) = lab_url() else { return };
    for flag in ["org.matrix.msc4143.stable", "org.matrix.msc4195.stable"] {
        if !common::advertises(&lab, flag).await {
            eprintln!("SKIPPED: server does not advertise {flag}");
            return;
        }
    }
    if !common::has_sticky_events(&lab).await {
        eprintln!("SKIPPED: this homeserver has no sticky events");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let store = StoreConfig {
        base: dir.path().to_str().unwrap().to_owned(),
        key: None,
    };
    let (names, legacy_level, sticky_level) = match policy {
        OutgoingCallPermission::Both => (("eitheradmin", "eithercaller"), 0, 0),
        OutgoingCallPermission::OnlySticky => (("stickyadmin", "stickycaller"), 50, 0),
        OutgoingCallPermission::ClosedSlot => (("closedadmin", "closedcaller"), 50, 0),
        OutgoingCallPermission::Neither => (("neitheradmin", "neithercaller"), 50, 50),
    };
    let (writer, caller, _rooms, _) = Box::pin(writer_and_reader(
        &lab,
        (&store, &store),
        names,
        "Outgoing permission",
        false,
    ))
    .await;
    let room = writer
        .app
        .client()
        .get_room(&matrix_sdk::ruma::RoomId::parse(&writer.room).unwrap())
        .unwrap();
    configure_call_memberships(
        &lab,
        &writer,
        legacy_level,
        sticky_level,
        policy != OutgoingCallPermission::ClosedSlot,
    )
    .await;
    let (on_rings, mut rings) = channel::<Vec<Ring>>();
    let _ringer = writer.app.subscribe_rings(on_rings);
    let (on_call, mut updates) = collecting::<CallUpdate>();
    let joined = caller.join_call(&writer.room, on_call).await;
    if matches!(
        policy,
        OutgoingCallPermission::Neither | OutgoingCallPermission::ClosedSlot
    ) {
        assert!(matches!(joined, Err(smaltino_core::Error::Call(_))));
        assert!(rings.borrow().is_empty());
        return;
    }
    let call = joined.unwrap();
    wait_for(&mut updates, "caller joined or was refused", |list| {
        list.iter().find_map(|update| match update {
            CallUpdate::Status {
                status: CallStatus::Joined,
            } => Some(Ok(())),
            CallUpdate::Ended { problem } => Some(Err(problem.clone())),
            _ => None,
        })
    })
    .await
    .expect("ordinary member can start this call");
    wait_for(&mut rings, "a real outgoing ring", |list| {
        list.iter()
            .any(|r| r.rings && r.room_id == writer.room && r.caller.user_id == caller.user_id())
            .then_some(())
    })
    .await;
    call.own_sfu()
        .await
        .expect("caller can access the SFU using the selected membership");
    let sticky = room.sticky_events().live().iter().any(|e| {
        e.key.sender.as_str() == caller.user_id()
            && e.key.event_type.to_string() == vermiculatum::sticky::STABLE_EVENT_TYPE
    });
    let legacy = vermiculatum_matrix_sdk::member_events(&room)
        .await
        .unwrap()
        .iter()
        .any(|e| e.sender == caller.user_id() && e.content["application"] == "m.call");
    assert_eq!(
        (legacy, sticky),
        (
            policy == OutgoingCallPermission::Both,
            policy == OutgoingCallPermission::OnlySticky
        )
    );
    call.leave();
}

#[tokio::test(flavor = "multi_thread")]
async fn ordinary_members_ring_with_sticky_when_call_state_is_restricted() {
    Box::pin(outgoing_call_with_levels(
        OutgoingCallPermission::OnlySticky,
    ))
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn ordinary_members_keep_state_membership_when_both_forms_are_permitted() {
    Box::pin(outgoing_call_with_levels(OutgoingCallPermission::Both)).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn an_outgoing_call_is_refused_when_neither_membership_is_permitted() {
    Box::pin(outgoing_call_with_levels(OutgoingCallPermission::Neither)).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn an_outgoing_call_in_a_restricted_room_respects_a_closed_slot() {
    Box::pin(outgoing_call_with_levels(
        OutgoingCallPermission::ClosedSlot,
    ))
    .await;
}

/// Two ordinary members, alone in a room where neither may write call.member state: one
/// calls, the other is rung and answers, and each sees the other in the call, the SFU open
/// to both. The caller starts in a stable sticky membership (`must_start_stably`), the
/// answerer answers in the same (`can_answer_stably`), and neither is in it by room state.
#[tokio::test(flavor = "multi_thread")]
#[allow(clippy::too_many_lines)] // one story, told in order
async fn two_ordinary_members_call_each_other_where_call_state_is_restricted() {
    use smaltino_core::{CallStatus, CallUpdate, Ring};
    let Some(lab) = lab_url() else { return };
    for flag in ["org.matrix.msc4143.stable", "org.matrix.msc4195.stable"] {
        if !common::advertises(&lab, flag).await {
            eprintln!("SKIPPED: server does not advertise {flag}");
            return;
        }
    }
    if !common::has_sticky_events(&lab).await {
        eprintln!("SKIPPED: this homeserver has no sticky events");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let store = StoreConfig {
        base: dir.path().to_str().unwrap().to_owned(),
        key: None,
    };
    let (writer, answerer, _answerer_sub, mut answerer_rooms) = Box::pin(writer_and_reader(
        &lab,
        (&store, &store),
        ("restrictedadmin", "restrictedanswerer"),
        "Restricted call of two",
        false,
    ))
    .await;
    if !common::offers_calls(&writer.app).await {
        eprintln!("SKIPPED: this homeserver offers no calls");
        return;
    }
    // A second ordinary member; then the room's creator, who may do anything, goes.
    let caller_name = format!("restrictedcaller{}", common::run());
    let caller_id = register(&lab, &caller_name, "caller-secret-1").await;
    let (caller, _caller_sub, mut caller_rooms) =
        syncing(&store, &lab, &caller_name, "caller-secret-1").await;
    writer
        .app
        .invite(&writer.room, caller_id.as_str())
        .await
        .unwrap();
    wait_for(&mut caller_rooms, "the caller's invitation", |rooms| {
        find(rooms, &writer.room).map(|_| ())
    })
    .await;
    caller.join_room(&writer.room).await.unwrap();
    configure_call_memberships(&lab, &writer, 50, 0, true).await;
    writer.app.leave_room(&writer.room).await.unwrap();
    for (rooms, who) in [
        (&mut caller_rooms, "the caller"),
        (&mut answerer_rooms, "the answerer"),
    ] {
        wait_for(rooms, &format!("{who} alone with the other"), |rooms| {
            find(rooms, &writer.room)
                .filter(|r| r.membership == Membership::Joined && r.member_count == 2)
                .map(|_| ())
        })
        .await;
    }

    let (on_rings, mut rings) = channel::<Vec<Ring>>();
    let _ringer = answerer.subscribe_rings(on_rings);
    let (on_call, mut calling) = collecting::<CallUpdate>();
    let call = caller
        .join_call(&writer.room, on_call)
        .await
        .expect("an ordinary member starts the call");
    wait_for(&mut calling, "the caller in the call", |all| {
        all.iter().find_map(|update| match update {
            CallUpdate::Status {
                status: CallStatus::Joined,
            } => Some(Ok(())),
            CallUpdate::Ended { problem } => Some(Err(problem.clone())),
            _ => None,
        })
    })
    .await
    .expect("the caller is in the call");
    let ring = wait_for(&mut rings, "the answerer rung", |list| {
        list.iter()
            .find(|r| r.rings && r.room_id == writer.room && r.caller.user_id == caller.user_id())
            .cloned()
    })
    .await;
    answerer
        .dismiss_ring_event(&writer.room, &ring.event_id)
        .unwrap();
    let (on_answer, mut answering) = collecting::<CallUpdate>();
    let answer = answerer
        .join_call(&writer.room, on_answer)
        .await
        .expect("an ordinary member answers");
    for (heard, own, other, who) in [
        (
            &mut answering,
            answerer.user_id(),
            caller.user_id(),
            "the answerer",
        ),
        (
            &mut calling,
            caller.user_id(),
            answerer.user_id(),
            "the caller",
        ),
    ] {
        wait_for(heard, &format!("{who} sees both in the call"), |all| {
            all.iter()
                .rev()
                .find_map(|update| match update {
                    CallUpdate::Members { members, .. } => Some(members),
                    CallUpdate::Ended { problem } => panic!("{who}'s call ended: {problem:?}"),
                    _ => None,
                })
                .filter(|members| {
                    members.iter().any(|m| m.own && m.user_id == own)
                        && members.iter().any(|m| !m.own && m.user_id == other)
                })
                .map(|_| ())
        })
        .await;
    }
    call.own_sfu().await.expect("the caller gets into the SFU");
    answer
        .own_sfu()
        .await
        .expect("the answerer gets into the SFU");

    let room = caller
        .client()
        .get_room(&matrix_sdk::ruma::RoomId::parse(&writer.room).unwrap())
        .unwrap();
    let sticky: Vec<(String, String)> = room
        .sticky_events()
        .live()
        .iter()
        .map(|e| (e.key.sender.to_string(), e.key.event_type.to_string()))
        .collect();
    let legacy = vermiculatum_matrix_sdk::member_events(&room)
        .await
        .unwrap()
        .iter()
        .any(|e| e.content["application"] == "m.call");
    for who in [caller.user_id(), answerer.user_id()] {
        assert!(
            sticky
                .iter()
                .any(|(sender, kind)| sender == who
                    && kind == vermiculatum::sticky::STABLE_EVENT_TYPE),
            "{who} joined in m.rtc.member: {sticky:?}"
        );
    }
    assert!(!legacy, "nobody is in the call by room state");
    answer.leave();
    call.leave();
}

/// Milliseconds since 1970, by this machine's clock.
fn epoch_ms() -> u64 {
    u64::try_from(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_millis(),
    )
    .unwrap()
}

/// The content of MSC4075's invitation to a call as the MSC has it now (`m.rtc.invite`): for
/// `mentions`, made at `sender_ts` and good for `lifetime` after, its sticky key the room's
/// call. No `notification_type`, intent or relation.
fn invitation(mentions: &serde_json::Value, sender_ts: u64, lifetime: u64) -> serde_json::Value {
    serde_json::json!({
        "slot_id": "m.call#ROOM", "sticky_key": "m.call#ROOM", "m.mentions": mentions,
        "sender_ts": sender_ts, "lifetime": lifetime,
    })
}

/// Sends `content` from `room`'s client as an `m.rtc.invite`, sticky for two minutes where the
/// homeserver keeps sticky events (the SDK sends an ordinary event elsewhere), encrypted in an
/// encrypted room; returns its ID.
async fn send_invitation(room: &matrix_sdk::Room, content: serde_json::Value) -> String {
    room.send_raw("m.rtc.invite", content)
        .with_sticky_duration(Duration::from_secs(120))
        .await
        .unwrap()
        .response
        .event_id
        .to_string()
}

/// Opens, or closes, the room's call slot (MSC4143) in `room`'s state, under its unstable
/// name, as a call app that sends MSC4075's invitation does: an invitation of the newer shape
/// is active only while its slot is open, and under the stable name only where the room has
/// the slot at all. The event ID of the slot's new state.
async fn room_call_slot(room: &matrix_sdk::Room, open: bool) -> String {
    room.send_state_event_raw(
        "org.matrix.msc4143.rtc.slot",
        "m.call#ROOM",
        serde_json::json!({
            "status": if open { "open" } else { "closed" },
            "application": { "type": "m.call" },
        }),
    )
    .await
    .unwrap()
    .event_id
    .to_string()
}

/// The content of MSC4075's invitation in the shape it has now under the older name, its
/// unstable one (`org.matrix.msc4075.rtc.notification`), as a call app sends it there: sticky,
/// keyed on its slot in MSC4354's unstable spelling, without `notification_type`.
fn older_invitation(
    mentions: &serde_json::Value,
    sender_ts: u64,
    lifetime: u64,
) -> serde_json::Value {
    serde_json::json!({
        "slot_id": "m.call#ROOM", "msc4354_sticky_key": "m.call#ROOM", "m.mentions": mentions,
        "sender_ts": sender_ts, "lifetime": lifetime,
    })
}

/// Sends `content` from `room`'s client under the older name of MSC4075's invitation, sticky
/// for two minutes where the homeserver keeps sticky events; returns its ID.
async fn send_older_invitation(room: &matrix_sdk::Room, content: serde_json::Value) -> String {
    room.send_raw("org.matrix.msc4075.rtc.notification", content)
        .with_sticky_duration(Duration::from_secs(120))
        .await
        .unwrap()
        .response
        .event_id
        .to_string()
}

/// Whether `rings`, as they came, ever had the ring of `event_id` on.
fn ever_rang(rings: &[Vec<smaltino_core::Ring>], event_id: &str) -> bool {
    rings.iter().flatten().any(|ring| ring.event_id == event_id)
}

/// MSC4075's invitation to a call in the form the MSC has now (`m.rtc.invite`, a sticky event
/// that does not say whether it rings) rings in a conversation of two, as a ring of the first
/// form does: one that the one who called gives up, or takes back, is missed, and its word
/// says so; one that is answered is not. Its ring is its notice: it is not announced as a
/// message as well. Where the homeserver keeps no sticky events (the lab's Synapse says
/// `org.matrix.msc4354` false), it is an ordinary event, in no client's map of sticky events
/// and so never active (MSC4075), as a membership of that form counts for nothing there: it
/// does not ring, is no word of a call and is not announced, while a ring of the first form
/// after it rings. In a room without encryption, and in an encrypted one.
#[allow(clippy::too_many_lines)] // one story, told in order
async fn an_invitation_in_a_conversation_of_two(encrypted: bool) {
    use smaltino_core::{CallStanding, Ring};
    let Some(lab) = lab_url() else { return };
    let sticky = common::has_sticky_events(&lab).await;
    let dir = tempfile::tempdir().unwrap();
    let store = StoreConfig {
        base: dir.path().to_str().unwrap().to_owned(),
        key: None,
    };
    let names = if encrypted {
        ("invtwoeva", "invtwofin")
    } else {
        ("invtwogus", "invtwohal")
    };
    let (writer, reader, _reader_sub, mut reader_rooms) = Box::pin(writer_and_reader(
        &lab,
        (&store, &store),
        names,
        "Bellows",
        encrypted,
    ))
    .await;
    let what = if encrypted { "encrypted" } else { "plain" };
    let (to_rings, mut rings) = collecting::<Vec<Ring>>();
    let _ringing = reader.subscribe_rings(to_rings);
    let (to_missed, mut missed) = collecting::<Ring>();
    let _missing = reader.subscribe_missed_calls(to_missed);
    let (on_news, news) = collecting::<Announcement>();
    let _news = reader.subscribe_announcements(on_news);
    let (on_items, mut items) = channel::<Vec<TimelineItem>>();
    let _timeline = reader.open_timeline(&writer.room, on_items).await.unwrap();
    let room_id = matrix_sdk::ruma::RoomId::parse(&writer.room).unwrap();
    let room = writer.app.client().get_room(&room_id).unwrap();
    let readers_room = reader.client().get_room(&room_id).unwrap();
    let reader_id = reader.user_id().to_owned();
    let for_reader = serde_json::json!({ "user_ids": [reader_id] });
    let ringing = |event_id: &str| {
        let event_id = event_id.to_owned();
        move |all: &Vec<Vec<Ring>>| all.last()?.iter().find(|r| r.event_id == event_id).cloned()
    };
    let gone = |event_id: &str| {
        let event_id = event_id.to_owned();
        move |all: &Vec<Vec<Ring>>| {
            all.last()
                .filter(|on| !on.iter().any(|r| r.event_id == event_id))
                .map(|_| ())
        }
    };
    let was_missed = |event_id: &str| {
        let event_id = event_id.to_owned();
        move |all: &Vec<Ring>| all.iter().any(|r| r.event_id == event_id).then_some(())
    };

    // The one who calls opens the room's call slot, is in the call, and invites the reader.
    room_call_slot(&room, true).await;
    in_call_by_state(&room, writer.id.as_str()).await;
    let given_up = send_invitation(&room, invitation(&for_reader, epoch_ms(), 90_000)).await;
    if !sticky {
        // An ordinary event, which a ring of the first form after it overtakes.
        let first = room
            .send_raw(
                "org.matrix.msc4075.rtc.notification",
                word_of_a_call("ring", &for_reader, epoch_ms(), 90_000),
            )
            .await
            .unwrap()
            .response
            .event_id
            .to_string();
        wait_for(&mut rings, "the ring of the first form", ringing(&first)).await;
        wait_for(&mut items, "the first form's word", |all| {
            call_standing(all, &first).map(|_| ())
        })
        .await;
        // (Whether an invitation counts is asked of the store: a moment.)
        tokio::time::sleep(Duration::from_secs(2)).await;
        assert!(
            !ever_rang(&rings.borrow(), &given_up),
            "{what}: an ordinary invitation rang"
        );
        assert_eq!(
            call_standing(&items.borrow(), &given_up),
            None,
            "{what}: an ordinary invitation is shown as the word of a call"
        );
        out_of_call_by_state(&room, writer.id.as_str()).await;
        wait_for(
            &mut missed,
            "the first form's ring missed",
            was_missed(&first),
        )
        .await;
        assert!(
            !missed.borrow().iter().any(|r| r.event_id == given_up),
            "{what}: an ordinary invitation was missed"
        );
        assert!(
            !news
                .borrow()
                .iter()
                .any(|n| n.event_id.as_deref() == Some(given_up.as_str())),
            "{what}: an ordinary invitation was announced"
        );
        return;
    }
    let ring = wait_for(&mut rings, "the invitation ringing", ringing(&given_up)).await;
    assert!(ring.rings, "{what}: {ring:?}");
    assert_eq!(ring.caller.user_id, writer.id.as_str(), "{what}");
    assert_eq!(ring.room_name, "Bellows", "{what}");
    // The room list shows it as the room's latest, as a ring of the first form ("Call").
    wait_for(&mut reader_rooms, "the invitation as the latest", |all| {
        (latest_text(all, &writer.room).as_deref() == Some("Call")).then_some(())
    })
    .await;
    wait_for(&mut items, "its word: the call on", |all| {
        (call_standing(all, &given_up) == Some(CallStanding::Ongoing)).then_some(())
    })
    .await;
    assert!(missed.borrow().is_empty(), "{what}: missed while it rings");
    // The one who called gives up: missed, and its word says so.
    out_of_call_by_state(&room, writer.id.as_str()).await;
    let lost = wait_for(&mut missed, "the invitation missed", |all: &Vec<Ring>| {
        all.iter().find(|r| r.event_id == given_up).cloned()
    })
    .await;
    assert_eq!(lost.caller.user_id, writer.id.as_str(), "{what}");
    wait_for(&mut rings, "its ring gone", gone(&given_up)).await;
    wait_for(&mut items, "its word: missed", |all| {
        (call_standing(all, &given_up) == Some(CallStanding::Missed)).then_some(())
    })
    .await;

    // Taken back by the one who called, still in the call: missed as well.
    in_call_by_state(&room, writer.id.as_str()).await;
    let taken_back = send_invitation(&room, invitation(&for_reader, epoch_ms(), 90_000)).await;
    wait_for(
        &mut rings,
        "the second invitation ringing",
        ringing(&taken_back),
    )
    .await;
    let back = send_invitation(&room, serde_json::json!({ "sticky_key": "m.call#ROOM" })).await;
    wait_for(
        &mut missed,
        "the invitation taken back, missed",
        was_missed(&taken_back),
    )
    .await;
    wait_for(&mut rings, "its ring gone", gone(&taken_back)).await;
    // What takes an invitation back is no word of a call, and no ring.
    assert_eq!(call_standing(&items.borrow(), &back), None, "{what}");
    assert!(!ever_rang(&rings.borrow(), &back), "{what}");
    out_of_call_by_state(&room, writer.id.as_str()).await;

    // Answered: no missed call, and its word says how long the call lasted.
    in_call_by_state(&room, writer.id.as_str()).await;
    let answered = send_invitation(&room, invitation(&for_reader, epoch_ms(), 90_000)).await;
    wait_for(
        &mut rings,
        "the third invitation ringing",
        ringing(&answered),
    )
    .await;
    in_call_by_state(&readers_room, reader_id.as_str()).await;
    wait_for(&mut rings, "the answered ring gone", gone(&answered)).await;
    tokio::time::sleep(Duration::from_millis(1_500)).await;
    out_of_call_by_state(&room, writer.id.as_str()).await;
    out_of_call_by_state(&readers_room, reader_id.as_str()).await;
    let talked = wait_for(
        &mut items,
        "the answered call over",
        |all| match call_standing(all, &answered) {
            Some(CallStanding::Ended {
                duration_ms: Some(ms),
            }) => Some(ms),
            _ => None,
        },
    )
    .await;
    assert!(
        talked >= 1_000,
        "{what}: the answered call lasted {talked} ms"
    );
    assert!(
        !missed.borrow().iter().any(|r| r.event_id == answered),
        "{what}: the answered invitation was missed"
    );
    // Each ring said by itself, none announced as a message.
    let said: Vec<_> = news.borrow().iter().map(|n| n.event_id.clone()).collect();
    for invited in [&given_up, &taken_back, &back, &answered] {
        assert!(
            !said
                .iter()
                .any(|id| id.as_deref() == Some(invited.as_str())),
            "{what}: an invitation announced as a message: {said:?}"
        );
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn an_invitation_rings_in_a_conversation_of_two() {
    Box::pin(an_invitation_in_a_conversation_of_two(false)).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn an_encrypted_invitation_rings_in_a_conversation_of_two() {
    Box::pin(an_invitation_in_a_conversation_of_two(true)).await;
}

/// A writer, a reader and one more, all in a room the writer made (without encryption), the
/// writer and the reader signed in and syncing: a room of three, where an invitation to a
/// call is told of, not rung.
async fn room_of_three(
    lab: &str,
    store: &StoreConfig,
    names: (&str, &str, &str),
) -> (App, App, String, Vec<RoomListHandle>) {
    let run = common::run();
    let (writer_name, reader_name, third_name) = (
        format!("{}{run}", names.0),
        format!("{}{run}", names.1),
        format!("{}{run}", names.2),
    );
    register(lab, &writer_name, "writer-secret-1").await;
    let reader_id = register(lab, &reader_name, "reader-secret-1").await;
    let third_id = register(lab, &third_name, "third-secret-1").await;
    let (writer, writer_sub, mut writer_rooms) =
        syncing(store, lab, &writer_name, "writer-secret-1").await;
    let (reader, reader_sub, mut reader_rooms) =
        syncing(store, lab, &reader_name, "reader-secret-1").await;
    let room = writer
        .create_room(
            Some("Studio"),
            &[reader_id.to_string(), third_id.to_string()],
            false,
            None,
        )
        .await
        .unwrap();
    wait_for(&mut reader_rooms, "the reader's invitation", |rooms| {
        find(rooms, &room).map(|_| ())
    })
    .await;
    reader.join_room(&room).await.unwrap();
    let third = api_login(lab, &third_name, "third-secret-1").await;
    api_join(lab, &third, &room).await;
    for (rooms, whose) in [(&mut writer_rooms, "writer"), (&mut reader_rooms, "reader")] {
        wait_for(
            rooms,
            &format!("three in the room, at the {whose}"),
            |rooms| {
                find(rooms, &room)
                    .filter(|r| r.member_count == 3 && r.membership == Membership::Joined)
                    .map(|_| ())
            },
        )
        .await;
    }
    (writer, reader, room, vec![writer_sub, reader_sub])
}

/// MSC4075's invitation to a call in the form the MSC has now, for the whole of a room of more
/// than two: it does not ring, but tells of the call, as a word of the first form that says
/// "notification" does: a ring that is not to ring, announced as a message ("Call"), and a
/// word of a call that is no missed call once its call is over. Where the homeserver keeps no
/// sticky events, nothing (see [`an_invitation_in_a_conversation_of_two`]), while a word of
/// the first form after it is told of.
#[tokio::test(flavor = "multi_thread")]
#[allow(clippy::too_many_lines)] // one story, told in order
async fn an_invitation_in_a_group_is_told_of_not_rung() {
    use smaltino_core::{CallStanding, Ring};
    let Some(lab) = lab_url() else { return };
    let sticky = common::has_sticky_events(&lab).await;
    let dir = tempfile::tempdir().unwrap();
    let store = StoreConfig {
        base: dir.path().to_str().unwrap().to_owned(),
        key: None,
    };
    let (writer, reader, room_id, _subs) =
        room_of_three(&lab, &store, ("invgrpivo", "invgrpjan", "invgrpkim")).await;
    let (to_rings, mut rings) = collecting::<Vec<Ring>>();
    let _ringing = reader.subscribe_rings(to_rings);
    let (to_missed, missed) = collecting::<Ring>();
    let _missing = reader.subscribe_missed_calls(to_missed);
    let (on_news, mut news) = collecting::<Announcement>();
    let _news = reader.subscribe_announcements(on_news);
    let (on_items, mut items) = channel::<Vec<TimelineItem>>();
    let _timeline = reader.open_timeline(&room_id, on_items).await.unwrap();
    let room = writer
        .client()
        .get_room(&matrix_sdk::ruma::RoomId::parse(&room_id).unwrap())
        .unwrap();
    let writer_id = writer.user_id().to_owned();
    let everyone = serde_json::json!({ "room": true });
    let announced = |event_id: &str| {
        let event_id = event_id.to_owned();
        move |all: &Vec<Announcement>| {
            all.iter()
                .find(|n| n.event_id.as_deref() == Some(event_id.as_str()))
                .cloned()
        }
    };

    room_call_slot(&room, true).await;
    in_call_by_state(&room, &writer_id).await;
    let told = send_invitation(&room, invitation(&everyone, epoch_ms(), 90_000)).await;
    if !sticky {
        let first = room
            .send_raw(
                "org.matrix.msc4075.rtc.notification",
                word_of_a_call("notification", &everyone, epoch_ms(), 90_000),
            )
            .await
            .unwrap()
            .response
            .event_id
            .to_string();
        let said = wait_for(&mut news, "the first form told of", announced(&first)).await;
        assert_eq!(said.text, "Call");
        wait_for(&mut items, "the first form's word", |all| {
            call_standing(all, &first).map(|_| ())
        })
        .await;
        tokio::time::sleep(Duration::from_secs(2)).await;
        assert!(
            !ever_rang(&rings.borrow(), &told),
            "an ordinary invitation was told of"
        );
        assert_eq!(call_standing(&items.borrow(), &told), None);
        assert!(
            !news
                .borrow()
                .iter()
                .any(|n| n.event_id.as_deref() == Some(told.as_str())),
            "an ordinary invitation was announced"
        );
        out_of_call_by_state(&room, &writer_id).await;
        return;
    }
    // Told of: on, but not ringing.
    let on = wait_for(&mut rings, "the invitation told of", |all| {
        all.last()?.iter().find(|r| r.event_id == told).cloned()
    })
    .await;
    assert!(!on.rings, "an invitation in a room of three rings: {on:?}");
    let said = wait_for(&mut news, "the invitation announced", announced(&told)).await;
    assert_eq!(said.text, "Call");
    wait_for(&mut items, "its word: the call on", |all| {
        (call_standing(all, &told) == Some(CallStanding::Ongoing)).then_some(())
    })
    .await;
    // Over with nobody but the one who called in it: over, and no missed call.
    tokio::time::sleep(Duration::from_millis(1_500)).await;
    out_of_call_by_state(&room, &writer_id).await;
    let ended = wait_for(
        &mut items,
        "its word: the call over",
        |all| match call_standing(all, &told) {
            Some(CallStanding::Ongoing | CallStanding::Started) | None => None,
            standing => standing,
        },
    )
    .await;
    assert!(
        matches!(ended, CallStanding::Ended { .. }),
        "the word of a call told of says {ended:?}"
    );
    wait_for(&mut rings, "no longer told of", |all| {
        all.last()
            .filter(|on| !on.iter().any(|r| r.event_id == told))
            .map(|_| ())
    })
    .await;
    assert!(missed.borrow().is_empty(), "missed: {:?}", missed.borrow());
}

/// A decline in the form MSC4075 has now (`m.rtc.decline`, a sticky event whose sticky key is
/// the ID of what it declines): smaltino declines an invitation of that form with one, by its
/// ring and from its notification, and the user's other device stops ringing; one who calls
/// with smaltino (whose ring is of the first form) hears it as a decline, as of the first
/// form. Where the homeserver keeps no sticky events an invitation does not ring, but declined
/// from its notification it is declined all the same; and its homeserver offers no calls to
/// call with.
#[tokio::test(flavor = "multi_thread")]
#[allow(clippy::too_many_lines)] // one story, told in order
async fn a_decline_in_the_form_msc4075_has_now() {
    use smaltino_core::{CallUpdate, Ring};
    let Some(lab) = lab_url() else { return };
    let sticky = common::has_sticky_events(&lab).await;
    let dir = tempfile::tempdir().unwrap();
    let store = StoreConfig {
        base: dir.path().to_str().unwrap().to_owned(),
        key: None,
    };
    let (writer, reader, _reader_sub, _) = Box::pin(writer_and_reader(
        &lab,
        (&store, &store),
        ("invnolea", "invnomax"),
        "Pugmill",
        false,
    ))
    .await;
    // The reader's other device.
    let other_dir = tempfile::tempdir().unwrap();
    let other_store = StoreConfig {
        base: other_dir.path().to_str().unwrap().to_owned(),
        key: None,
    };
    let (other, _other_sub, mut other_rooms) = syncing(
        &other_store,
        &lab,
        &format!("invnomax{}", common::run()),
        "reader-secret-1",
    )
    .await;
    wait_for(&mut other_rooms, "the room on the other device", |rooms| {
        find(rooms, &writer.room)
            .filter(|r| r.membership == Membership::Joined)
            .map(|_| ())
    })
    .await;
    let (to_rings, mut rings) = collecting::<Vec<Ring>>();
    let _ringing = reader.subscribe_rings(to_rings);
    let (to_other_rings, mut other_rings) = collecting::<Vec<Ring>>();
    let _other_ringing = other.subscribe_rings(to_other_rings);
    let (to_other_missed, other_missed) = collecting::<Ring>();
    let _other_missing = other.subscribe_missed_calls(to_other_missed);
    let room_id = matrix_sdk::ruma::RoomId::parse(&writer.room).unwrap();
    let room = writer.app.client().get_room(&room_id).unwrap();
    let reader_id = reader.user_id().to_owned();
    let for_reader = serde_json::json!({ "user_ids": [reader_id] });
    // The decline of `event_id` in the room's history, as the one who called reads it there.
    let writers_token = token(&writer.app);
    let declined = |event_id: &str, what: &'static str| {
        let (lab, token, room, event_id) = (
            lab.clone(),
            writers_token.clone(),
            writer.room.clone(),
            event_id.to_owned(),
        );
        async move {
            let started = std::time::Instant::now();
            loop {
                let history: serde_json::Value = reqwest::Client::new()
                    .get(format!(
                        "{lab}/_matrix/client/v3/rooms/{room}/messages?dir=b&limit=50"
                    ))
                    .bearer_auth(&token)
                    .send()
                    .await
                    .expect("lab server reachable")
                    .json()
                    .await
                    .expect("a JSON response");
                let found = history["chunk"].as_array().and_then(|chunk| {
                    chunk
                        .iter()
                        .find(|d| {
                            d["type"] == "m.rtc.decline"
                                && d["content"]["m.relates_to"]["event_id"] == event_id.as_str()
                        })
                        .cloned()
                });
                if let Some(found) = found {
                    eprintln!("{:>6} ms  {what}", started.elapsed().as_millis());
                    return found;
                }
                assert!(
                    started.elapsed() < common::TIMEOUT,
                    "timed out waiting for {what}"
                );
                tokio::time::sleep(Duration::from_millis(250)).await;
            }
        }
    };
    // A decline of the invitation `event_id` as the MSC has it.
    let as_the_msc_has_it = |decline: &serde_json::Value, event_id: &str| {
        assert_eq!(decline["sender"], reader_id.as_str(), "{decline}");
        assert_eq!(decline["content"]["sticky_key"], event_id, "{decline}");
        // (Under MSC4354's unstable name of the key as well, as memberships have it.)
        assert_eq!(
            decline["content"]["msc4354_sticky_key"], event_id,
            "{decline}"
        );
        assert_eq!(
            decline["content"]["m.relates_to"]["rel_type"], "m.reference",
            "{decline}"
        );
        eprintln!("the decline: {decline}");
        if sticky {
            let duration = ["sticky", "msc4354_sticky"]
                .iter()
                .find_map(|field| decline[*field]["duration_ms"].as_u64());
            assert!(
                duration.is_some_and(|ms| ms >= 90_000),
                "not sticky for as long as the invitation holds: {decline}"
            );
        }
    };

    room_call_slot(&room, true).await;
    in_call_by_state(&room, writer.id.as_str()).await;
    if sticky {
        // Declined by its ring: the reader's other device stops ringing, and has no missed call.
        let rung = send_invitation(&room, invitation(&for_reader, epoch_ms(), 90_000)).await;
        for (on, which) in [
            (&mut rings, "here"),
            (&mut other_rings, "on the other device"),
        ] {
            wait_for(on, &format!("the invitation ringing {which}"), |all| {
                all.last()?.iter().find(|r| r.event_id == rung).map(|_| ())
            })
            .await;
        }
        reader.decline_ring(&writer.room).await.unwrap();
        let decline = declined(&rung, "the decline, at the caller").await;
        as_the_msc_has_it(&decline, &rung);
        wait_for(
            &mut other_rings,
            "the ring gone on the other device",
            |all| {
                all.last()
                    .filter(|on| !on.iter().any(|r| r.event_id == rung))
                    .map(|_| ())
            },
        )
        .await;
        tokio::time::sleep(Duration::from_secs(2)).await;
        assert!(
            !other_missed.borrow().iter().any(|r| r.event_id == rung),
            "a ring declined on the other device was missed there"
        );
    }
    // Declined from its notification, which knows only its event (here before the reader's
    // device heard it, or where it is an ordinary event and does not ring).
    reader.pause().await.unwrap();
    let noted = send_invitation(&room, invitation(&for_reader, epoch_ms(), 90_000)).await;
    reader.resume().await.unwrap();
    reader
        .decline_ring_event(&writer.room, &noted)
        .await
        .unwrap();
    let decline = declined(&noted, "the decline from its notification, at the caller").await;
    as_the_msc_has_it(&decline, &noted);
    assert!(
        !ever_rang(&rings.borrow(), &noted),
        "a ring declined from its notification rang"
    );
    out_of_call_by_state(&room, writer.id.as_str()).await;

    // Smaltino calls, with a ring of the first form, and the reader declines it in the form the
    // MSC has now: the call hears it.
    let (to_call, mut heard) = collecting::<CallUpdate>();
    let call = match writer.app.join_call(&writer.room, to_call).await {
        Ok(call) => call,
        Err(e) => {
            eprintln!("SKIPPED the call: this homeserver offers no calls ({e})");
            return;
        }
    };
    let joined = wait_for(&mut heard, "in the call, or told why not", |all| {
        all.iter().find_map(|u| match u {
            CallUpdate::Status {
                status: smaltino_core::CallStatus::Joined,
            } => Some(true),
            CallUpdate::Ended { problem: Some(_) } => Some(false),
            _ => None,
        })
    })
    .await;
    if !joined {
        eprintln!("SKIPPED the call: this homeserver offers no calls");
        return;
    }
    let ring = wait_for(&mut rings, "the call's ring at the reader", |all| {
        all.last()?.iter().find(|r| r.rings).cloned()
    })
    .await;
    // (Over the API: the SDK would send `m.rtc.decline` as MSC4310's type, ruma's other name
    // for it.)
    let declined = reqwest::Client::new()
        .put(format!(
            "{lab}/_matrix/client/v3/rooms/{}/send/m.rtc.decline/no{}?org.matrix.msc4354.sticky_duration_ms=120000",
            writer.room,
            common::run()
        ))
        .bearer_auth(token(&reader))
        .json(&serde_json::json!({
            "m.relates_to": { "rel_type": "m.reference", "event_id": ring.event_id },
            "sticky_key": ring.event_id,
        }))
        .send()
        .await
        .unwrap();
    assert!(declined.status().is_success(), "{}", declined.status());
    wait_for(&mut heard, "the decline, in the call", |all| {
        all.iter()
            .any(|u| matches!(u, CallUpdate::Declined { user_id, .. } if user_id == reader_id.as_str()))
            .then_some(())
    })
    .await;
    call.leave();
}

/// A device woken for MSC4075's invitation to a call in the form the MSC has now, as iOS's
/// extension and the web's service worker are (`woken.rs`): a ring in a conversation of two,
/// a call told of in a room of three, and nothing for one that takes an invitation back.
/// Where the homeserver keeps no sticky events, nothing for any invitation. In a plain room the
/// one who made the room invites, for the room; in an encrypted one the other, by name (see
/// [`woken_for_a_ring`]). And what became of such a ring, read by a woken device
/// (`ring_end.rs`): given up when the one who called took it back, in a plain room.
#[tokio::test(flavor = "multi_thread")]
#[allow(clippy::too_many_lines)] // one story, told in order
async fn woken_for_an_invitation() {
    use smaltino_core::{RingEnd, ring_end};
    let Some(lab) = lab_url() else { return };
    let sticky = common::has_sticky_events(&lab).await;
    for (encrypted, names) in [
        (false, ("invwakeoda", "invwakepim")),
        (true, ("invwakeqin", "invwakeros")),
    ] {
        let what = if encrypted { "encrypted" } else { "plain" };
        let dir = tempfile::tempdir().unwrap();
        let store = StoreConfig {
            base: dir.path().to_str().unwrap().to_owned(),
            key: None,
        };
        let (writer, reader, reader_sub, _) = Box::pin(writer_and_reader(
            &lab,
            (&store, &store),
            names,
            "Kick wheel",
            encrypted,
        ))
        .await;
        let Writer {
            app: writer_app,
            id: writer_id,
            room: room_id,
            _rooms: writer_sub,
            ..
        } = writer;
        // The room's call slot, opened by the one who made the room.
        room_call_slot(
            &writer_app
                .client()
                .get_room(&matrix_sdk::ruma::RoomId::parse(&room_id).unwrap())
                .unwrap(),
            true,
        )
        .await;
        let (caller, caller_id, _still_syncing, session, woken_id) = if encrypted {
            reader
                .client()
                .get_room(&matrix_sdk::ruma::RoomId::parse(&room_id).unwrap())
                .unwrap()
                .send_raw(
                    "m.room.message",
                    serde_json::json!({ "msgtype": "m.text", "body": "here too" }),
                )
                .await
                .unwrap();
            wait_until_known(&reader, &writer_app).await;
            let reader_id = UserId::parse(reader.user_id()).unwrap();
            let session = put_away(writer_app, writer_sub).await;
            (reader, reader_id, reader_sub, session, writer_id)
        } else {
            let reader_id = UserId::parse(reader.user_id()).unwrap();
            let session = put_away(reader, reader_sub).await;
            (writer_app, writer_id, writer_sub, session, reader_id)
        };
        let room = caller
            .client()
            .get_room(&matrix_sdk::ruma::RoomId::parse(&room_id).unwrap())
            .unwrap();
        let mentions = if encrypted {
            serde_json::json!({ "user_ids": [woken_id] })
        } else {
            serde_json::json!({ "room": true })
        };

        let invited = send_invitation(&room, invitation(&mentions, epoch_ms(), 60_000)).await;
        let woken = woken_for(&session, None, &room_id, &invited, what).await;
        if sticky {
            let (ring, _) = rung_by(woken);
            assert!(ring.rings, "{what}: {ring:?}");
            assert_eq!(ring.event_id, invited, "{what}");
            assert_eq!(ring.caller.user_id, caller_id.as_str(), "{what}");
            assert_eq!(ring.room_name, "Kick wheel", "{what}");
        } else {
            assert_eq!(woken, Woken::Nothing, "{what}: an ordinary invitation");
        }
        // Taken back: nothing to tell of.
        let back = send_invitation(&room, serde_json::json!({ "sticky_key": "m.call#ROOM" })).await;
        let woken = woken_for(&session, None, &room_id, &back, what).await;
        assert_eq!(woken, Woken::Nothing, "{what}: a withdrawal");
        // The same shape under the older name, its unstable one: the same, though the SDK
        // cannot read it as the first form.
        let older =
            send_older_invitation(&room, older_invitation(&mentions, epoch_ms(), 60_000)).await;
        let woken = woken_for(&session, None, &room_id, &older, what).await;
        if sticky {
            let (ring, _) = rung_by(woken);
            assert!(ring.rings, "{what}, under the older name: {ring:?}");
            assert_eq!(ring.event_id, older, "{what}");
            assert_eq!(ring.caller.user_id, caller_id.as_str(), "{what}");
        } else {
            assert_eq!(
                woken,
                Woken::Nothing,
                "{what}: an ordinary invitation, older name"
            );
        }
        let back = send_older_invitation(
            &room,
            serde_json::json!({ "msc4354_sticky_key": "m.call#ROOM" }),
        )
        .await;
        let woken = woken_for(&session, None, &room_id, &back, what).await;
        assert_eq!(woken, Woken::Nothing, "{what}: a withdrawal, older name");
        // What became of a ring taken back, where that can be read: at the first look that
        // shows it (through a proxy, which shows the looks: see `read_at_its_first_look`).
        if sticky && !encrypted {
            let proxy = Proxy::start(&lab);
            let mut looking_session = session.clone();
            looking_session.homeserver = proxy.url().to_owned();
            let look = |rung: &str| {
                let (session, room_id) = (looking_session.clone(), room_id.clone());
                let rung = rung.to_owned();
                tokio::spawn(async move {
                    ring_end(&session, &room_id, &rung, Duration::from_secs(20)).await
                })
            };
            in_call_by_state(&room, caller_id.as_str()).await;
            let rung = send_invitation(&room, invitation(&mentions, epoch_ms(), 60_000)).await;
            let began = last_through(&proxy).await;
            let looking = look(&rung);
            tokio::time::sleep(Duration::from_secs(2)).await;
            assert!(!looking.is_finished(), "over before it was taken back");
            let back =
                send_invitation(&room, serde_json::json!({ "sticky_key": "m.call#ROOM" })).await;
            assert_eq!(looking.await.unwrap(), RingEnd::GivenUp);
            read_at_its_first_look(&proxy, began, ("messages", &literally(&back)), "taken back")
                .await;
            // Redacted by the one who called: taken back as well (MSC4075).
            let rung = send_invitation(&room, invitation(&mentions, epoch_ms(), 60_000)).await;
            let began = last_through(&proxy).await;
            let looking = look(&rung);
            tokio::time::sleep(Duration::from_secs(2)).await;
            assert!(!looking.is_finished(), "over before it was redacted");
            let redaction = room
                .redact(
                    <&matrix_sdk::ruma::EventId>::try_from(rung.as_str()).unwrap(),
                    None,
                    None,
                )
                .await
                .unwrap()
                .event_id
                .to_string();
            assert_eq!(looking.await.unwrap(), RingEnd::GivenUp, "redacted");
            read_at_its_first_look(
                &proxy,
                began,
                ("messages", &literally(&redaction)),
                "redacted",
            )
            .await;
            // Its slot closed: no longer active.
            let rung = send_invitation(&room, invitation(&mentions, epoch_ms(), 60_000)).await;
            let began = last_through(&proxy).await;
            let looking = look(&rung);
            tokio::time::sleep(Duration::from_secs(2)).await;
            assert!(!looking.is_finished(), "over before its slot closed");
            let closed = room_call_slot(&room, false).await;
            assert_eq!(looking.await.unwrap(), RingEnd::GivenUp, "its slot closed");
            let slot = ("state", literally(&closed));
            read_at_its_first_look(&proxy, began, (slot.0, &slot.1), "its slot closed").await;
            // Not active while it is closed.
            let closed = send_invitation(&room, invitation(&mentions, epoch_ms(), 60_000)).await;
            let woken = woken_for(&session, None, &room_id, &closed, what).await;
            assert_eq!(woken, Woken::Nothing, "{what}: its slot closed");
            room_call_slot(&room, true).await;
            out_of_call_by_state(&room, caller_id.as_str()).await;
        }
        drop(caller);
    }

    // In a room of three: told of, not rung.
    let dir = tempfile::tempdir().unwrap();
    let store = StoreConfig {
        base: dir.path().to_str().unwrap().to_owned(),
        key: None,
    };
    let (writer, reader, room_id, mut subs) =
        room_of_three(&lab, &store, ("invwakesam", "invwaketon", "invwakeuna")).await;
    let reader_sub = subs.pop().unwrap();
    let session = put_away(reader, reader_sub).await;
    let room = writer
        .client()
        .get_room(&matrix_sdk::ruma::RoomId::parse(&room_id).unwrap())
        .unwrap();
    let everyone = serde_json::json!({ "room": true });
    room_call_slot(&room, true).await;
    let told = send_invitation(&room, invitation(&everyone, epoch_ms(), 60_000)).await;
    let woken = woken_for(&session, None, &room_id, &told, "room of three").await;
    let older = send_older_invitation(&room, older_invitation(&everyone, epoch_ms(), 60_000)).await;
    let woken_older = woken_for(&session, None, &room_id, &older, "room of three, older").await;
    if sticky {
        let (ring, _) = rung_by(woken);
        assert!(
            !ring.rings,
            "an invitation rings in a room of three: {ring:?}"
        );
        assert_eq!(ring.event_id, told);
        let (ring, _) = rung_by(woken_older);
        assert!(
            !ring.rings,
            "an invitation under the older name rings in a room of three: {ring:?}"
        );
        assert_eq!(ring.event_id, older);
    } else {
        assert_eq!(
            woken_older,
            Woken::Nothing,
            "an ordinary invitation under the older name in a room of three"
        );
        assert_eq!(
            woken,
            Woken::Nothing,
            "an ordinary invitation in a room of three"
        );
    }
}

/// The text the room list shows under the name of the room `room_id`, from its latest event.
fn latest_text(rooms: &[RoomSummary], room_id: &str) -> Option<String> {
    find(rooms, room_id).and_then(|room| room.latest.as_ref().map(|latest| latest.text.clone()))
}

/// The event of `event_id` in the history of `room` as `token`'s account reads it, once it is
/// there and `found` says it is the one, polling.
async fn in_history(
    lab: &str,
    token: &str,
    room: &str,
    what: &str,
    found: impl Fn(&serde_json::Value) -> bool,
) -> serde_json::Value {
    let started = std::time::Instant::now();
    loop {
        let history: serde_json::Value = reqwest::Client::new()
            .get(format!(
                "{lab}/_matrix/client/v3/rooms/{room}/messages?dir=b&limit=50"
            ))
            .bearer_auth(token)
            .send()
            .await
            .expect("lab server reachable")
            .json()
            .await
            .expect("a JSON response");
        if let Some(event) = history["chunk"]
            .as_array()
            .and_then(|chunk| chunk.iter().find(|event| found(event)).cloned())
        {
            return event;
        }
        assert!(
            started.elapsed() < common::TIMEOUT,
            "timed out waiting for {what}"
        );
        tokio::time::sleep(Duration::from_millis(250)).await;
    }
}

/// MSC4075's invitation in the shape it has now under the older name, which is its unstable
/// name until the MSC is accepted (`org.matrix.msc4075.rtc.notification`, sticky, keyed on its
/// slot, without `notification_type`), is an invitation as under the stable name: in a
/// conversation of two it rings, its word tells of the call and the room list shows it as the
/// room's latest ("Call"); given up, taken back under the same name, or redacted, it is a
/// missed call; declined by its ring, the caller has MSC4075's decline under its unstable name
/// (MSC4310's), sticky with the invitation as its sticky key. None of it is announced as a
/// message, and what takes it back is no item at all. (Before, it said "notification" by
/// saying nothing: it did not ring, and the SDK could not read it.) Where the homeserver
/// keeps no sticky events, it is an ordinary event that counts for nothing, as under the
/// stable name.
#[tokio::test(flavor = "multi_thread")]
#[allow(clippy::too_many_lines)] // one story, told in order
async fn an_invitation_under_the_older_name_rings_as_an_invitation() {
    use smaltino_core::{CallStanding, Ring};
    let Some(lab) = lab_url() else { return };
    let sticky = common::has_sticky_events(&lab).await;
    let dir = tempfile::tempdir().unwrap();
    let store = StoreConfig {
        base: dir.path().to_str().unwrap().to_owned(),
        key: None,
    };
    let (writer, reader, _reader_sub, mut reader_rooms) = Box::pin(writer_and_reader(
        &lab,
        (&store, &store),
        ("rfoldann", "rfoldbea"),
        "Treadle",
        false,
    ))
    .await;
    let (to_rings, mut rings) = collecting::<Vec<Ring>>();
    let _ringing = reader.subscribe_rings(to_rings);
    let (to_missed, mut missed) = collecting::<Ring>();
    let _missing = reader.subscribe_missed_calls(to_missed);
    let (on_news, news) = collecting::<Announcement>();
    let _news = reader.subscribe_announcements(on_news);
    let (on_items, mut items) = channel::<Vec<TimelineItem>>();
    let _timeline = reader.open_timeline(&writer.room, on_items).await.unwrap();
    let room_id = matrix_sdk::ruma::RoomId::parse(&writer.room).unwrap();
    let room = writer.app.client().get_room(&room_id).unwrap();
    let reader_id = reader.user_id().to_owned();
    let for_reader = serde_json::json!({ "user_ids": [reader_id] });
    let ringing = |event_id: &str| {
        let event_id = event_id.to_owned();
        move |all: &Vec<Vec<Ring>>| all.last()?.iter().find(|r| r.event_id == event_id).cloned()
    };
    let gone = |event_id: &str| {
        let event_id = event_id.to_owned();
        move |all: &Vec<Vec<Ring>>| {
            all.last()
                .filter(|on| !on.iter().any(|r| r.event_id == event_id))
                .map(|_| ())
        }
    };
    let was_missed = |event_id: &str| {
        let event_id = event_id.to_owned();
        move |all: &Vec<Ring>| all.iter().any(|r| r.event_id == event_id).then_some(())
    };
    let shows = |text: &'static str| {
        let room = writer.room.clone();
        move |all: &Vec<RoomSummary>| {
            (latest_text(all, &room).as_deref() == Some(text)).then_some(())
        }
    };

    room.send_raw(
        "m.room.message",
        serde_json::json!({ "msgtype": "m.text", "body": "kettle on" }),
    )
    .await
    .unwrap();
    wait_for(
        &mut reader_rooms,
        "the message as the latest",
        shows("kettle on"),
    )
    .await;
    in_call_by_state(&room, writer.id.as_str()).await;
    let given_up =
        send_older_invitation(&room, older_invitation(&for_reader, epoch_ms(), 90_000)).await;
    if !sticky {
        // An ordinary event, which a ring of the first form after it overtakes.
        let first = room
            .send_raw(
                "org.matrix.msc4075.rtc.notification",
                word_of_a_call("ring", &for_reader, epoch_ms(), 90_000),
            )
            .await
            .unwrap()
            .response
            .event_id
            .to_string();
        wait_for(&mut rings, "the ring of the first form", ringing(&first)).await;
        wait_for(&mut items, "the first form's word", |all| {
            call_standing(all, &first).map(|_| ())
        })
        .await;
        tokio::time::sleep(Duration::from_secs(2)).await;
        assert!(
            !ever_rang(&rings.borrow(), &given_up),
            "an ordinary invitation under the older name rang"
        );
        assert_eq!(call_standing(&items.borrow(), &given_up), None);
        out_of_call_by_state(&room, writer.id.as_str()).await;
        return;
    }
    let ring = wait_for(
        &mut rings,
        "the invitation under the older name ringing",
        ringing(&given_up),
    )
    .await;
    assert!(ring.rings, "{ring:?}");
    assert_eq!(ring.caller.user_id, writer.id.as_str());
    wait_for(&mut items, "its word: the call on", |all| {
        (call_standing(all, &given_up) == Some(CallStanding::Ongoing)).then_some(())
    })
    .await;
    wait_for(
        &mut reader_rooms,
        "the invitation as the latest",
        shows("Call"),
    )
    .await;
    // The one who called gives up: missed, and its word says so.
    out_of_call_by_state(&room, writer.id.as_str()).await;
    wait_for(&mut missed, "the invitation missed", was_missed(&given_up)).await;
    wait_for(&mut items, "its word: missed", |all| {
        (call_standing(all, &given_up) == Some(CallStanding::Missed)).then_some(())
    })
    .await;

    // Taken back under the same name, the one who called still in the call: missed.
    in_call_by_state(&room, writer.id.as_str()).await;
    let taken_back =
        send_older_invitation(&room, older_invitation(&for_reader, epoch_ms(), 90_000)).await;
    wait_for(
        &mut rings,
        "the second invitation ringing",
        ringing(&taken_back),
    )
    .await;
    let back = send_older_invitation(
        &room,
        serde_json::json!({ "msc4354_sticky_key": "m.call#ROOM" }),
    )
    .await;
    wait_for(&mut missed, "taken back, missed", was_missed(&taken_back)).await;
    wait_for(&mut rings, "its ring gone", gone(&taken_back)).await;

    // Redacted by the one who called: missed as well (MSC4075).
    let redacted =
        send_older_invitation(&room, older_invitation(&for_reader, epoch_ms(), 90_000)).await;
    wait_for(
        &mut rings,
        "the third invitation ringing",
        ringing(&redacted),
    )
    .await;
    room.redact(
        <&matrix_sdk::ruma::EventId>::try_from(redacted.as_str()).unwrap(),
        None,
        None,
    )
    .await
    .unwrap();
    wait_for(&mut missed, "redacted, missed", was_missed(&redacted)).await;
    wait_for(&mut rings, "its ring gone", gone(&redacted)).await;

    // Declined by its ring: MSC4075's decline under its unstable name.
    let declined =
        send_older_invitation(&room, older_invitation(&for_reader, epoch_ms(), 90_000)).await;
    wait_for(
        &mut rings,
        "the fourth invitation ringing",
        ringing(&declined),
    )
    .await;
    reader.decline_ring(&writer.room).await.unwrap();
    let writers_token = token(&writer.app);
    let decline = in_history(&lab, &writers_token, &writer.room, "the decline", |event| {
        event["type"] == "org.matrix.msc4310.rtc.decline"
            && event["content"]["m.relates_to"]["event_id"] == declined.as_str()
    })
    .await;
    eprintln!("the decline: {decline}");
    assert_eq!(decline["sender"], reader_id.as_str(), "{decline}");
    assert_eq!(
        decline["content"]["msc4354_sticky_key"], declined,
        "{decline}"
    );
    // (Under MSC4354's stable name of the key as well, as memberships have it.)
    assert_eq!(decline["content"]["sticky_key"], declined, "{decline}");
    assert_eq!(
        decline["content"]["m.relates_to"]["rel_type"], "m.reference",
        "{decline}"
    );
    let duration = ["sticky", "msc4354_sticky"]
        .iter()
        .find_map(|field| decline[*field]["duration_ms"].as_u64());
    assert!(
        duration.is_some_and(|ms| ms >= 90_000),
        "not sticky for as long as the invitation holds: {decline}"
    );
    wait_for(&mut rings, "the declined ring gone", gone(&declined)).await;
    tokio::time::sleep(Duration::from_secs(2)).await;
    assert!(
        !missed.borrow().iter().any(|r| r.event_id == declined),
        "a declined invitation was missed"
    );
    out_of_call_by_state(&room, writer.id.as_str()).await;

    // What takes an invitation back is no item at all ("Unsupported message" before), and none
    // of it was announced as a message.
    assert!(
        !items.borrow().iter().any(|item| matches!(
            item,
            TimelineItem::Event { event_id: Some(id), .. } if *id == back
        )),
        "the withdrawal is an item"
    );
    let said: Vec<_> = news.borrow().iter().map(|n| n.event_id.clone()).collect();
    for invited in [&given_up, &taken_back, &back, &redacted, &declined] {
        assert!(
            !said
                .iter()
                .any(|id| id.as_deref() == Some(invited.as_str())),
            "an invitation announced as a message: {said:?}"
        );
    }
}

/// MSC4075's invitation of the newer shape is active only while the room's state has its
/// slot open (`m.rtc.slot`, here under MSC4143's unstable name, with `status` `open`): one for
/// a closed slot does not ring, under either name, and one ringing ends as a missed call when
/// its slot closes. Under the stable name the slot has to be there; under the older name a
/// slot without an event counts as open, as the reference client calls without one. A ring
/// of the first form goes by the call's memberships alone, and rings with its slot closed.
#[tokio::test(flavor = "multi_thread")]
#[allow(clippy::too_many_lines)] // one story, told in order
async fn an_invitation_rings_only_while_its_slot_is_open() {
    use smaltino_core::Ring;
    let Some(lab) = lab_url() else { return };
    let sticky = common::has_sticky_events(&lab).await;
    let dir = tempfile::tempdir().unwrap();
    let store = StoreConfig {
        base: dir.path().to_str().unwrap().to_owned(),
        key: None,
    };
    let (writer, reader, _reader_sub, _) = Box::pin(writer_and_reader(
        &lab,
        (&store, &store),
        ("rfslotcid", "rfslotdot"),
        "Kiln",
        false,
    ))
    .await;
    let (to_rings, mut rings) = collecting::<Vec<Ring>>();
    let _ringing = reader.subscribe_rings(to_rings);
    let (to_missed, mut missed) = collecting::<Ring>();
    let _missing = reader.subscribe_missed_calls(to_missed);
    let room_id = matrix_sdk::ruma::RoomId::parse(&writer.room).unwrap();
    let room = writer.app.client().get_room(&room_id).unwrap();
    let reader_id = reader.user_id().to_owned();
    let for_reader = serde_json::json!({ "user_ids": [reader_id] });
    let ringing = |event_id: &str| {
        let event_id = event_id.to_owned();
        move |all: &Vec<Vec<Ring>>| all.last()?.iter().find(|r| r.event_id == event_id).cloned()
    };
    let gone = |event_id: &str| {
        let event_id = event_id.to_owned();
        move |all: &Vec<Vec<Ring>>| {
            all.last()
                .filter(|on| !on.iter().any(|r| r.event_id == event_id))
                .map(|_| ())
        }
    };
    let elsewhere = |content: serde_json::Value, key: &str| {
        let mut content = content;
        content["slot_id"] = "m.call#elsewhere".into();
        content[key] = "m.call#elsewhere".into();
        content
    };

    in_call_by_state(&room, writer.id.as_str()).await;
    room_call_slot(&room, false).await;
    // The first form, naming the room's call as its slot: it rings all the same.
    let mut first_word = word_of_a_call("ring", &for_reader, epoch_ms(), 90_000);
    first_word["slot_id"] = "m.call#ROOM".into();
    let first = room
        .send_raw("org.matrix.msc4075.rtc.notification", first_word)
        .await
        .unwrap()
        .response
        .event_id
        .to_string();
    wait_for(&mut rings, "the first form ringing", ringing(&first)).await;
    reader.decline_ring(&writer.room).await.unwrap();
    wait_for(&mut rings, "the first form declined", gone(&first)).await;
    if !sticky {
        eprintln!(
            "SKIPPED the rest: every invitation of the newer shape is an ordinary event here"
        );
        out_of_call_by_state(&room, writer.id.as_str()).await;
        return;
    }

    // Opened: it rings; closed while it rings: missed.
    room_call_slot(&room, true).await;
    let open = send_invitation(&room, invitation(&for_reader, epoch_ms(), 90_000)).await;
    wait_for(&mut rings, "the invitation ringing", ringing(&open)).await;
    room_call_slot(&room, false).await;
    wait_for(&mut missed, "the slot closed, missed", |all: &Vec<Ring>| {
        all.iter().any(|r| r.event_id == open).then_some(())
    })
    .await;
    wait_for(&mut rings, "its ring gone", gone(&open)).await;

    // Its slot closed (and not opened again: within its time it would be active then): not
    // under either name.
    let closed_stable = send_invitation(&room, invitation(&for_reader, epoch_ms(), 90_000)).await;
    let closed_older =
        send_older_invitation(&room, older_invitation(&for_reader, epoch_ms(), 90_000)).await;
    // A slot without an event: not under the stable name; under the older name it rings.
    let missing_stable = send_invitation(
        &room,
        elsewhere(invitation(&for_reader, epoch_ms(), 90_000), "sticky_key"),
    )
    .await;
    let missing_older = send_older_invitation(
        &room,
        elsewhere(
            older_invitation(&for_reader, epoch_ms(), 90_000),
            "msc4354_sticky_key",
        ),
    )
    .await;
    eprintln!(
        "first {first}, open {open}, closed {closed_stable} {closed_older}, missing \
         {missing_stable} {missing_older}"
    );
    wait_for(
        &mut rings,
        "the older name ringing for a slot without an event",
        ringing(&missing_older),
    )
    .await;
    reader.decline_ring(&writer.room).await.unwrap();
    wait_for(&mut rings, "that one declined", gone(&missing_older)).await;
    // (A ring looks for its slot for two seconds before it gives up on it.)
    tokio::time::sleep(Duration::from_secs(4)).await;
    for (inactive, what) in [
        (&closed_stable, "for a closed slot"),
        (&closed_older, "under the older name, for a closed slot"),
        (&missing_stable, "for a slot without an event"),
    ] {
        assert!(
            !ever_rang(&rings.borrow(), inactive),
            "an invitation {what} rang"
        );
        assert!(
            !missed.borrow().iter().any(|r| r.event_id == *inactive),
            "an invitation {what} was missed"
        );
    }
    out_of_call_by_state(&room, writer.id.as_str()).await;
}

/// A link that opened the app from outside (`matrix:`, matrix.to or the project's own
/// links.smaltino.org) leads where one in a message does: to a room the user is in, at the
/// message it names; to the question whether to join one they are not in; to a person. Also
/// right after signing in, before the first sync has brought the user's rooms (the sign-in
/// comes between the link and its following): the server says which rooms they are in.
#[tokio::test(flavor = "multi_thread")]
async fn links_from_outside_lead_where_they_name_also_before_the_first_sync() {
    let Some(lab) = lab_url() else { return };
    let dir = tempfile::tempdir().unwrap();
    let store = StoreConfig {
        base: dir.path().to_str().unwrap().to_owned(),
        key: None,
    };
    let run = common::run();
    // (Names no other test of this program registers: they all share `run`.)
    let (ada, bea) = (format!("linka{run}"), format!("linko{run}"));
    let ada_id = register(&lab, &ada, "ada-secret-1").await;
    let bea_id = register(&lab, &bea, "bea-secret-1").await;
    let server = ada_id.server_name().to_owned();
    let ada_token = api_login(&lab, &ada, "ada-secret-1").await;
    let bea_token = api_login(&lab, &bea, "bea-secret-1").await;
    let wheel = api_create_public_room(&lab, &ada_token, "Wheel", &format!("wheel-o-{run}")).await;
    api_say(&lab, &ada_token, &wheel, "the wheel turns").await;
    let glaze = api_create_public_room(&lab, &bea_token, "Glaze", &format!("glaze-o-{run}")).await;

    // Signed in, not synced: nothing of her rooms is here yet.
    let app = App::login(&store, &lab, &ada, "ada-secret-1", "core test")
        .await
        .unwrap();
    assert!(
        app.client()
            .get_room(<&matrix_sdk::ruma::RoomId>::try_from(wheel.as_str()).unwrap())
            .is_none()
    );

    let to_wheel = app
        .link_target(&format!("matrix:r/wheel-o-{run}:{server}"))
        .await
        .unwrap()
        .expect("a matrix: URI of a room is a link into Matrix");
    assert_eq!(to_wheel.room_id.as_deref(), Some(wheel.as_str()));
    assert!(
        to_wheel.joined,
        "she is in the wheel room, as the server says"
    );
    assert_eq!(to_wheel.address, None);

    let event = "$some-message";
    let local = wheel.trim_start_matches('!');
    let to_message = app
        .link_target(&format!(
            "matrix:roomid/{local}/e/{}?via={server}&action=join",
            event.trim_start_matches('$')
        ))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(to_message.room_id.as_deref(), Some(wheel.as_str()));
    assert_eq!(to_message.event_id.as_deref(), Some(event));
    assert!(to_message.joined);

    let to_glaze = app
        .link_target(&format!(
            "https://links.smaltino.org/#/%23glaze-o-{run}:{server}"
        ))
        .await
        .unwrap()
        .expect("the project's own link is a link into Matrix");
    assert_eq!(to_glaze.room_id.as_deref(), Some(glaze.as_str()));
    assert!(!to_glaze.joined, "she is not in the glaze room");
    assert_eq!(
        to_glaze.address.as_deref(),
        Some(format!("#glaze-o-{run}:{server}").as_str())
    );

    let to_bea = app
        .link_target(&format!("matrix:u/{}?action=chat", &bea_id.as_str()[1..]))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(to_bea.user_id.as_deref(), Some(bea_id.as_str()));
    assert_eq!(to_bea.room_id, None);

    // Once synced, the same, from what is here.
    let (on_rooms, mut rooms) = channel::<Vec<RoomSummary>>();
    let _rooms = app.subscribe_rooms(Box::new(move |list| on_rooms(list.rooms)));
    app.start_sync().await;
    wait_for(&mut rooms, "the wheel room listed", |list| {
        find(list, &wheel).map(|_| ())
    })
    .await;
    let again = app
        .link_target(&format!("https://matrix.to/#/%23wheel-o-{run}:{server}"))
        .await
        .unwrap()
        .unwrap();
    assert!(again.joined);
    assert_eq!(again.room_id.as_deref(), Some(wheel.as_str()));
    // Not a link into Matrix: for a browser.
    assert!(
        app.link_target("https://links.smaltino.org/oauth")
            .await
            .unwrap()
            .is_none()
    );
    app.stop_sync().await;
}
