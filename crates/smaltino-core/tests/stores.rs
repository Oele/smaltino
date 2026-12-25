//! A device's stores outlive the build that made them: an app updated in place opens the
//! session store, the crypto store, the event cache and the media store that the version
//! before wrote, with whatever SQLite and SDK the new one has. These tests open stores kept
//! from an earlier build, each folder `tests/fixtures/stores-*`, without any server.
//!
//! A folder is made by `make_a_store_fixture`, with the build whose stores are to be kept,
//! against the lab server (which it needs only while making it):
//!
//! ```text
//! SMALTINO_LAB_URL=http://localhost:38008 SMALTINO_STORE_FIXTURE=tests/fixtures/stores-NAME \
//!     cargo test -p smaltino-core --test stores -- --ignored make_a_store_fixture
//! ```
//!
//! (The folder is named from the root of the repository, and must not be there yet.) Keep
//! the folders of earlier builds when adding one: a device may come from any of them.

use std::path::{Path, PathBuf};

use matrix_sdk::{
    media::{MediaFormat, MediaRequestParameters},
    ruma::{
        OwnedMxcUri, RoomId,
        events::{room::MediaSource, room::encrypted::OriginalSyncRoomEncryptedEvent},
        serde::Raw,
    },
};
use serde::{Deserialize, Serialize};
use smaltino_core::{App, Session, StoreConfig, TimelineItem};

mod common;
use common::{TIMEOUT, channel, find, lab_url, register, syncing, text_of, wait_for};

const PICTURE: &[u8] = include_bytes!("../../../tests/fixtures/picture.png");

/// The room the fixture's user made, and what was said in it.
const ROOM_NAME: &str = "Kept from before";
const TEXTS: [&str; 3] = [
    "the first thing said",
    "a second, in the same room",
    "and a third, the last",
];

/// Where a restored app's homeserver is: nowhere (nothing listens on the discard port), so
/// that all it shows comes from its stores.
const NOWHERE: &str = "http://127.0.0.1:9";

/// The access token a fixture's session has: none, as nothing is asked of a server.
const NOT_A_TOKEN: &str = "not-a-token-the-test-runs-offline";

/// The key the fixture's stores are encrypted with, as the apps on a device encrypt theirs.
fn store_key() -> Vec<u8> {
    (0..32u8)
        .map(|n| n.wrapping_mul(53).wrapping_add(3))
        .collect()
}

/// What a fixture's `fixture.json` holds besides the store: what to look for in it.
#[derive(Serialize, Deserialize)]
struct Fixture {
    /// What made the store, said for the people reading this: the SDK and the SQLite.
    made_by: String,
    /// The session to restore. Its `store` is the folder beside this, and is opened from a
    /// copy; its `homeserver` is not asked, and so its access token is a stand-in
    /// ([`NOT_A_TOKEN`]): no token goes into the repository, not even a lab server's.
    session: Session,
    ed25519: String,
    room: String,
    /// A message as the server holds it, encrypted, and its text: it can be read only with
    /// the room key in the crypto store.
    encrypted_event: serde_json::Value,
    encrypted_text: String,
    /// A picture fetched once, which the media store keeps (it is `PICTURE`).
    picture: OwnedMxcUri,
}

/// The fixtures, each the folder of one.
fn fixtures() -> Vec<PathBuf> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures");
    let mut found: Vec<PathBuf> = std::fs::read_dir(&dir)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| {
            path.is_dir()
                && path
                    .file_name()
                    .and_then(|name| name.to_str())
                    .is_some_and(|name| name.starts_with("stores-"))
        })
        .collect();
    found.sort();
    found
}

/// Which SQLite last wrote the database `file`, from its header: as "3.53.2".
fn written_by(file: &Path) -> String {
    let header = std::fs::read(file).unwrap();
    let number = u32::from_be_bytes(header[96..100].try_into().unwrap());
    format!(
        "{}.{}.{}",
        number / 1_000_000,
        number / 1000 % 1000,
        number % 1000
    )
}

/// The version of `package` in the lock file: what this build has of it.
fn locked(package: &str) -> String {
    let lock = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../Cargo.lock");
    let lock = std::fs::read_to_string(lock).unwrap();
    let entry = format!("name = \"{package}\"\nversion = \"");
    let at = lock.find(&entry).expect("the package in Cargo.lock") + entry.len();
    lock[at..].split('"').next().unwrap().to_owned()
}

/// Stores kept from earlier builds open, offline, with all they held: who the device is
/// and its keys (the crypto store), its room (the session store), the conversation as it
/// opens without a server (the event cache), a message that needs the room's key to be
/// read (the crypto store's room keys), and a picture (the media store). The stores are
/// opened from a copy: opening may write to them.
#[tokio::test(flavor = "multi_thread")]
async fn stores_made_by_an_earlier_build_open() {
    common::init_logging();
    let fixtures = fixtures();
    assert!(!fixtures.is_empty(), "no tests/fixtures/stores-* folder");
    for dir in fixtures {
        Box::pin(opens(&dir)).await;
    }
}

async fn opens(dir: &Path) {
    let fixture: Fixture =
        serde_json::from_str(&std::fs::read_to_string(dir.join("fixture.json")).unwrap()).unwrap();
    eprintln!("{}: {}", dir.display(), fixture.made_by);
    assert_eq!(
        fixture.session.matrix.tokens.access_token, NOT_A_TOKEN,
        "a fixture holds no token"
    );
    let copy = tempfile::tempdir().unwrap();
    let store = copy.path().join("store");
    std::fs::create_dir(&store).unwrap();
    for entry in std::fs::read_dir(dir.join("store")).unwrap() {
        let file = entry.unwrap().path();
        std::fs::copy(&file, store.join(file.file_name().unwrap())).unwrap();
    }
    let mut session = fixture.session.clone();
    store.to_str().unwrap().clone_into(&mut session.store);
    NOWHERE.clone_into(&mut session.homeserver);
    let app = App::restore(session, Some(&store_key())).await.unwrap();
    let client = app.client();

    // Who the device is, and its keys.
    assert_eq!(app.user_id(), fixture.session.matrix.meta.user_id.as_str());
    assert_eq!(
        client.device_id(),
        Some(&*fixture.session.matrix.meta.device_id)
    );
    assert_eq!(
        client.encryption().ed25519_key().await.as_deref(),
        Some(fixture.ed25519.as_str()),
        "the device's own key"
    );
    let identity = client.encryption().cross_signing_status().await;
    assert!(
        identity
            .as_ref()
            .is_some_and(matrix_sdk::encryption::CrossSigningStatus::is_complete),
        "the user's identity, with its private keys: {identity:?}"
    );

    // The room, in the list as the app shows it before any sync.
    let (on_rooms, mut rooms) = channel::<Vec<smaltino_core::RoomSummary>>();
    let listed = app.subscribe_rooms(Box::new(move |list| on_rooms(list.rooms)));
    wait_for(&mut rooms, "the room in the list", |rooms| {
        find(rooms, &fixture.room)
            .filter(|room| room.name == ROOM_NAME && room.is_encrypted)
            .map(|_| ())
    })
    .await;

    // The conversation, from the event cache. A store from before matrix-sdk-sqlite 0.20 has
    // its event cache emptied on opening, once, by that release's migration (#7443): what
    // was said comes back with the next sync, and the conversation opens, empty, without it.
    let room_id = RoomId::parse(&fixture.room).unwrap();
    let (on_items, mut items) = channel::<Vec<TimelineItem>>();
    let timeline = app.open_timeline(&fixture.room, on_items).await.unwrap();
    if fixture.made_by.starts_with("matrix-sdk-sqlite 0.19.") {
        let (cache, _drop) = client
            .event_cache()
            .expect("the event cache")
            .room(&room_id)
            .await
            .unwrap();
        assert!(
            cache.events().await.unwrap().is_empty(),
            "the event cache of a store from SDK 0.19, emptied by 0.20's migration"
        );
    } else {
        wait_for(&mut items, "what was said, from the event cache", |items| {
            let texts: Vec<&str> = items.iter().filter_map(text_of).collect();
            (texts == TEXTS).then_some(())
        })
        .await;
    }

    // A message read with the room key that the crypto store holds.
    let room = client.get_room(&room_id).expect("the room is known");
    let event: Raw<OriginalSyncRoomEncryptedEvent> =
        serde_json::from_value(fixture.encrypted_event.clone()).unwrap();
    let decrypted = room.decrypt_event(&event, None).await.unwrap();
    let decrypted: serde_json::Value = serde_json::from_str(decrypted.raw().json().get()).unwrap();
    assert_eq!(
        decrypted["content"]["body"].as_str(),
        Some(fixture.encrypted_text.as_str()),
        "the message decrypted: {decrypted}"
    );

    // The picture, from the media store (there is no server to fetch it from).
    let picture = client
        .media()
        .get_media_content(&picture_request(fixture.picture.clone()), true)
        .await
        .unwrap();
    assert!(picture == PICTURE, "the picture from the media store");
    drop(timeline);
    drop(listed);
}

fn picture_request(uri: OwnedMxcUri) -> MediaRequestParameters {
    MediaRequestParameters {
        source: MediaSource::Plain(uri),
        format: MediaFormat::File,
    }
}

/// Makes a fixture for `stores_made_by_an_earlier_build_open`, in the folder that
/// `SMALTINO_STORE_FIXTURE` names: a user signs in on the lab server, with an identity and
/// a key backup as every new account has, makes an encrypted room, says [`TEXTS`] in it and
/// fetches a picture; then the app is paused, which closes its stores, and they are copied.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "makes a fixture: run by hand, see the top of this file"]
#[allow(clippy::too_many_lines)] // one story, told in order
async fn make_a_store_fixture() {
    let Some(lab) = lab_url() else { return };
    let out = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(std::env::var("SMALTINO_STORE_FIXTURE").expect("SMALTINO_STORE_FIXTURE is set"));
    assert!(!out.exists(), "{} is there already", out.display());
    let dir = tempfile::tempdir().unwrap();
    let store = StoreConfig {
        base: dir.path().to_str().unwrap().to_owned(),
        key: Some(store_key()),
    };
    let name = format!("kept{}", common::run());
    register(&lab, &name, "kept-secret-1").await;
    let (app, rooms, mut rooms_seen) = syncing(&store, &lab, &name, "kept-secret-1").await;
    let client = app.client().clone();

    // The identity a new account is given, in full.
    let started = std::time::Instant::now();
    while !client
        .encryption()
        .cross_signing_status()
        .await
        .as_ref()
        .is_some_and(matrix_sdk::encryption::CrossSigningStatus::is_complete)
    {
        assert!(
            started.elapsed() < TIMEOUT,
            "no identity for the new account"
        );
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }

    let room = app
        .create_room(Some(ROOM_NAME), &[], true, None)
        .await
        .unwrap();
    wait_for(&mut rooms_seen, "the room", |rooms| {
        find(rooms, &room).filter(|r| r.is_encrypted).map(|_| ())
    })
    .await;
    let (on_items, mut items) = channel::<Vec<TimelineItem>>();
    let timeline = app.open_timeline(&room, on_items).await.unwrap();
    for text in TEXTS {
        timeline.send_text(text).await.unwrap();
    }
    // Each one sent, and back from the server: in the event cache, in the order they were
    // said. (A sync answer that brings only the first of one's own quick messages puts it
    // below the later ones until the next answer: matrix-org/matrix-rust-sdk#6398. A fixture
    // made in that moment keeps them in that order.)
    let sent = wait_for(&mut items, "the messages, in order", |items| {
        let sent: Vec<(String, String)> = items
            .iter()
            .filter_map(|item| match item {
                TimelineItem::Event {
                    event_id: Some(id), ..
                } => text_of(item).map(|text| (id.clone(), text.to_owned())),
                _ => None,
            })
            .collect();
        let texts: Vec<&str> = sent.iter().map(|(_, text)| text.as_str()).collect();
        (texts == TEXTS).then_some(sent)
    })
    .await;

    // The second message as the server has it.
    let (event_id, encrypted_text) = sent[1].clone();
    let encrypted_event: serde_json::Value = reqwest::Client::new()
        .get(format!(
            "{lab}/_matrix/client/v3/rooms/{room}/event/{event_id}"
        ))
        .bearer_auth(&app.session().matrix.tokens.access_token)
        .send()
        .await
        .expect("lab server reachable")
        .json()
        .await
        .expect("a JSON response");
    assert_eq!(encrypted_event["type"], "m.room.encrypted");

    // A picture, fetched as a conversation fetches one: the media store keeps it.
    let picture = client
        .media()
        .upload(&mime::IMAGE_PNG, PICTURE.to_vec(), None)
        .await
        .unwrap()
        .content_uri;
    let fetched = client
        .media()
        .get_media_content(&picture_request(picture.clone()), true)
        .await
        .unwrap();
    assert!(fetched == PICTURE);

    let ed25519 = client.encryption().ed25519_key().await.unwrap();
    drop(timeline);
    drop(rooms);
    // The stores closed, every file of them, as an app that is put away closes them.
    app.pause().await.unwrap();
    let session = app.session().clone();
    let kept = Path::new(&session.store);
    // (A database closed for the last time takes its log and its shared memory with it.)
    let started = std::time::Instant::now();
    let files = loop {
        let files: Vec<PathBuf> = std::fs::read_dir(kept)
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .collect();
        if files
            .iter()
            .all(|file| file.extension().is_some_and(|e| e == "sqlite3"))
        {
            break files;
        }
        assert!(
            started.elapsed() < TIMEOUT,
            "a store closed has only its databases: {files:?}"
        );
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    };
    std::fs::create_dir_all(out.join("store")).unwrap();
    for file in &files {
        std::fs::copy(file, out.join("store").join(file.file_name().unwrap())).unwrap();
    }
    let written = written_by(&kept.join(matrix_sdk::STATE_STORE_DATABASE_NAME));
    // (Where it is kept beside this, as it is opened: the folder `store`. And without the
    // tokens, which the stores themselves do not hold.)
    let mut session = session;
    "store".clone_into(&mut session.store);
    NOT_A_TOKEN.clone_into(&mut session.matrix.tokens.access_token);
    session.matrix.tokens.refresh_token = None;
    let fixture = Fixture {
        made_by: format!(
            "matrix-sdk-sqlite {}, libsqlite3-sys {}, SQLite {}",
            locked("matrix-sdk-sqlite"),
            locked("libsqlite3-sys"),
            written,
        ),
        session,
        ed25519,
        room,
        encrypted_event,
        encrypted_text,
        picture,
    };
    std::fs::write(
        out.join("fixture.json"),
        serde_json::to_string_pretty(&fixture).unwrap() + "\n",
    )
    .unwrap();
    eprintln!("made {}: {}", out.display(), fixture.made_by);
}

/// An app that syncs while nothing happens, for `SMALTINO_AT_REST` seconds (20 without it), to
/// see from outside what that costs the device. The SDK renews the lock on the key store twenty
/// times a second meanwhile, and each of those waited for the disk (December 2026; mended in
/// `vendor/matrix-sdk-sqlite`):
///
/// ```text
/// strace -f -c -e trace=fsync,fdatasync target/debug/…/stores-… --ignored --exact an_app_at_rest
/// ```
#[tokio::test(flavor = "multi_thread")]
#[ignore = "measures nothing by itself: run by hand under strace"]
async fn an_app_at_rest() {
    let Some(lab) = lab_url() else { return };
    let dir = tempfile::tempdir().unwrap();
    let store = StoreConfig {
        base: dir.path().to_str().unwrap().to_owned(),
        key: Some(store_key()),
    };
    let name = format!("rest{}", common::run());
    register(&lab, &name, "rest-secret-1").await;
    let (_app, _rooms, _seen) = syncing(&store, &lab, &name, "rest-secret-1").await;
    let rest = std::env::var("SMALTINO_AT_REST").map_or(20, |secs| secs.parse().unwrap());
    tokio::time::sleep(std::time::Duration::from_secs(rest)).await;
}
