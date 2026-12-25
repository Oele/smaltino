//! Packs made of pictures that another service holds (`src/stickers/mastodon.rs`,
//! `signal.rs`): the emoji of a Mastodon server, and a sticker pack of Signal's. The service
//! is a stand-in here, never a real one; the homeserver is the lab's.
//!
//! They run like the tests in `lab.rs`, when `SMALTINO_LAB_URL` is set.

use serde_json::json;
use smaltino_core::{App, Error, ImagePack, ServerEmoji, StoreConfig};
use wiremock::{
    Mock, MockServer, ResponseTemplate,
    matchers::{method, path},
};

mod common;
use common::{find, lab_url, register, syncing, wait_for};

const PASSWORD: &str = "outside-secret-1";
const PICTURE: &[u8] = include_bytes!("../../../tests/fixtures/picture.png");

/// The two people of these tests: ada made the room, ben may not change its packs.
struct Two {
    ada: App,
    ben: App,
    room: String,
    _running: Vec<Box<dyn std::any::Any>>,
}

async fn two(lab: &str, name: &str) -> Two {
    // The stand-in is on plain HTTP, as in the apps' own test builds.
    smaltino_core::allow_plain_http(true);
    let dir = tempfile::tempdir().unwrap();
    let store = StoreConfig {
        base: dir.path().to_str().unwrap().to_owned(),
        key: None,
    };
    let run = common::run();
    let (ada, ben) = (format!("{name}ada{run}"), format!("{name}ben{run}"));
    register(lab, &ada, PASSWORD).await;
    let ben_id = register(lab, &ben, PASSWORD).await;
    let (ada, ada_rooms, _) = syncing(&store, lab, &ada, PASSWORD).await;
    let (ben, ben_rooms, mut list) = syncing(&store, lab, &ben, PASSWORD).await;
    let room = ada
        .create_room(Some("Kiln"), &[ben_id.to_string()], false, None)
        .await
        .unwrap();
    wait_for(&mut list, "the invitation", |list| {
        find(list, &room).map(|_| ())
    })
    .await;
    ben.join_room(&room).await.unwrap();
    Two {
        ada,
        ben,
        room,
        _running: vec![Box::new(ada_rooms), Box::new(ben_rooms), Box::new(dir)],
    }
}

async fn answers(server: &MockServer, at: &str, answer: ResponseTemplate) {
    Mock::given(method("GET"))
        .and(path(at))
        .respond_with(answer)
        .mount(server)
        .await;
}

fn bytes(bytes: &[u8]) -> ResponseTemplate {
    ResponseTemplate::new(200).set_body_bytes(bytes)
}

/// What was asked of the stand-in, and that none of it says who asks.
async fn asked(server: &MockServer) -> Vec<String> {
    let asked = server.received_requests().await.unwrap();
    for one in &asked {
        for header in ["authorization", "cookie", "referer", "origin"] {
            assert!(!one.headers.contains_key(header), "{header}");
        }
        assert_eq!(one.headers["user-agent"], "Smaltino");
        assert_eq!(one.url.query(), None);
    }
    asked.iter().map(|one| one.url.path().to_owned()).collect()
}

fn names(pack: &ImagePack) -> Vec<&str> {
    pack.images.iter().map(|image| &*image.name).collect()
}

/// The packs that rooms hold, as `app` is offered them in `room`; waited for until there is one.
async fn of_rooms(app: &App, room: &str) -> Vec<ImagePack> {
    for _ in 0..100 {
        let mut packs = app.emoticon_packs(room).await.unwrap();
        packs.extend(app.image_packs(room).await.unwrap());
        packs.retain(|pack| pack.room_id.is_some() && !pack.images.is_empty());
        if !packs.is_empty() {
            return packs;
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
    panic!("no pack came");
}

/// Whom the one pack of `room` with pictures is owed to, as its page says.
async fn credit(app: &App, room: &str) -> Option<String> {
    let mut packs = app.room_packs(room).await.unwrap().packs;
    packs.retain(|pack| !pack.images.is_empty());
    assert_eq!(packs.len(), 1);
    packs.remove(0).attribution
}

async fn own(app: &App, room: &str) -> ImagePack {
    let packs = app.image_packs(room).await.unwrap();
    packs.into_iter().find(|p| p.room_id.is_none()).unwrap()
}

/// The parental lock closes this as well: it is no way round it.
async fn while_locked(app: &App, room: &str, refused: impl AsyncFnOnce()) {
    app.set_parental_code("24680").await.unwrap();
    app.set_parental(true, vec![room.to_owned()], vec![])
        .await
        .unwrap();
    assert!(app.lock_parental().locked);
    refused().await;
    app.unlock_parental("24680").unwrap();
    app.set_parental(false, vec![], vec![]).await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn emoji_of_a_mastodon_server_are_shown_first_and_go_into_a_pack() {
    let Some(lab) = lab_url() else { return };
    let two = two(&lab, "toot").await;
    let server = MockServer::start().await;
    let at = server.uri();
    let emoji = |name: &str, picture: &str, group: Option<&str>| {
        json!({"shortcode": name, "url": format!("{at}/media/{picture}"), "static_url": "x",
            "visible_in_picker": true, "category": group})
    };
    let list = json!([
        emoji("wave", "wave.png", None),
        emoji("flame", "flame.png", Some("Clay")),
        emoji("bowl", "bowl.png", Some("Clay")),
        emoji("gone", "gone.png", Some("Clay")),
        emoji("page", "page.html", Some("Clay")),
    ]);
    answers(
        &server,
        "/api/v1/custom_emojis",
        ResponseTemplate::new(200).set_body_json(list),
    )
    .await;
    for picture in ["wave", "flame", "bowl"] {
        answers(&server, &format!("/media/{picture}.png"), bytes(PICTURE)).await;
    }
    answers(&server, "/media/page.html", bytes(b"<html></html>")).await;

    // What it is called is said without asking it.
    let name = at.strip_prefix("http://").unwrap();
    assert_eq!(two.ada.emoji_server(&at).as_deref(), Some(name));
    assert_eq!(two.ada.emoji_server("no server"), None);
    assert_eq!(asked(&server).await, [""; 0]);

    let shown = two.ben.server_emoji(&at).await.unwrap();
    assert_eq!((&*shown.server, shown.cut), (name, false));
    let groups: Vec<_> = shown
        .groups
        .iter()
        .map(|group| {
            let names: Vec<_> = group.emoji.iter().map(|one| &*one.name).collect();
            (group.name.as_deref(), names)
        })
        .collect();
    assert_eq!(
        groups,
        [
            (Some("Clay"), vec!["bowl", "flame", "gone", "page"]),
            (None, vec!["wave"])
        ]
    );
    assert_eq!(asked(&server).await, ["/api/v1/custom_emojis"]);
    let every: Vec<ServerEmoji> = shown.groups.into_iter().flat_map(|g| g.emoji).collect();
    let picture = two.ben.server_emoji_picture(&every[0].url).await.unwrap();
    assert_eq!(picture, PICTURE);
    assert!(two.ben.server_emoji_picture(&every[3].url).await.is_err());

    // Who may not change the room's packs has them for themselves; nothing is fetched to
    // find out that the room is not theirs.
    let before = asked(&server).await.len();
    let to_room = async |app: &App, title: &str, some: Vec<ServerEmoji>| {
        app.bring_server_emoji(Some(&two.room), title, &at, some)
            .await
    };
    let refused = to_room(&two.ben, "Clay", every.clone()).await;
    assert!(matches!(refused, Err(Error::CannotAddEmoji)));
    let untitled = to_room(&two.ada, " ", every.clone()).await;
    assert!(matches!(untitled, Err(Error::BadPackDetails)));
    assert!(to_room(&two.ada, "Clay", vec![]).await.is_err());
    assert_eq!(asked(&server).await.len(), before);

    // The one that is gone and the one that is no picture are left out, and counted.
    let done = to_room(&two.ada, "Clay", every.clone()).await.unwrap();
    assert_eq!((done.added, done.left_out), (3, 2));
    let packs = of_rooms(&two.ben, &two.room).await;
    assert_eq!(packs.len(), 1);
    assert_eq!(packs[0].name, "Clay");
    assert_eq!(names(&packs[0]), ["bowl", "flame", "wave"]);
    assert_eq!(credit(&two.ada, &two.room).await.as_deref(), Some(name));
    assert!(packs[0].images.iter().all(|i| i.url.starts_with("mxc://")));

    // For oneself, twice: a name is only one's.
    for expected in [vec!["bowl"], vec!["bowl", "bowl_2"]] {
        let done = two
            .ben
            .bring_server_emoji(None, "", &at, every[..1].to_vec())
            .await
            .unwrap();
        assert_eq!((done.added, done.left_out), (1, 0));
        let mine = two.ben.emoticon_packs(&two.room).await.unwrap();
        let mine = mine.into_iter().find(|p| p.room_id.is_none()).unwrap();
        assert_eq!(names(&mine), expected);
        assert_eq!(mine.attribution.as_deref(), Some(name));
    }
    // Where none can be had, nothing is written.
    let none = to_room(&two.ada, "Ash", every[2..4].to_vec()).await;
    assert!(none.is_err());
    assert_eq!(of_rooms(&two.ben, &two.room).await.len(), 1);

    let before = asked(&server).await.len();
    while_locked(&two.ben, &two.room, async || {
        let app = &two.ben;
        assert!(app.server_emoji(&at).await.is_err());
        assert!(app.server_emoji_picture(&every[0].url).await.is_err());
        let brought = app.bring_server_emoji(None, "", &at, every.clone());
        assert!(brought.await.is_err());
    })
    .await;
    assert_eq!(asked(&server).await.len(), before);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_sticker_pack_of_signals_is_shown_first_and_made_a_pack() {
    let Some(lab) = lab_url() else { return };
    let two = two(&lab, "signal").await;
    let server = MockServer::start().await;
    let pack = "0123456789abcdef0123456789abcdef";
    let store = format!("/stickers/{pack}");
    for (at, locked) in [
        (
            "manifest.proto",
            &include_bytes!("../../../tests/fixtures/signal/manifest.proto")[..],
        ),
        ("full/0", include_bytes!("../../../tests/fixtures/signal/0")),
        ("full/1", include_bytes!("../../../tests/fixtures/signal/1")),
        ("full/2", include_bytes!("../../../tests/fixtures/signal/2")),
    ] {
        answers(&server, &format!("{store}/{at}"), bytes(locked)).await;
    }
    let link = format!(
        "{}/addstickers/#pack_id={pack}&pack_key={}",
        server.uri(),
        "a1".repeat(32)
    );

    let shown = two.ben.signal_pack(&link).await.unwrap();
    assert_eq!(shown.title.as_deref(), Some("Clay cups"));
    assert_eq!(shown.author.as_deref(), Some("Ada Potter"));
    let emoji: Vec<_> = shown.stickers.iter().map(|s| s.emoji.as_deref()).collect();
    assert_eq!(emoji, [Some("☕"), Some("🐱"), Some("☕")]);
    assert_eq!(asked(&server).await, [format!("{store}/manifest.proto")]);
    let picture = two.ben.signal_sticker(&link, 1).await.unwrap();
    assert!(picture.starts_with(b"\x89PNG"));
    assert!(two.ben.signal_sticker(&link, 2).await.is_err());

    let room = Some(&*two.room);
    let refused = two.ben.bring_signal_pack(room, "Cups", &link).await;
    assert!(matches!(refused, Err(Error::CannotAddEmoji)));
    let done = two.ada.bring_signal_pack(room, "Cups", &link).await;
    let done = done.unwrap();
    assert_eq!((done.added, done.left_out), (2, 1));
    let packs = of_rooms(&two.ben, &two.room).await;
    assert_eq!(packs.len(), 1);
    assert_eq!(packs[0].name, "Cups");
    assert_eq!(names(&packs[0]), ["cat", "coffee"]);
    assert_eq!(packs[0].images[0].body, "🐱");
    // Its maker stays named.
    let owed = credit(&two.ada, &two.room).await;
    assert_eq!(owed.as_deref(), Some("Ada Potter"));
    // Stickers, not emoji.
    let emoji = two.ben.emoticon_packs(&two.room).await.unwrap();
    assert!(emoji.iter().all(|pack| pack.room_id.is_none()));

    let done = two.ben.bring_signal_pack(None, "", &link).await.unwrap();
    assert_eq!((done.added, done.left_out), (2, 1));
    let mine = own(&two.ben, &two.room).await;
    assert_eq!(names(&mine), ["cat", "coffee"]);
    assert_eq!(mine.attribution.as_deref(), Some("Ada Potter"));

    let other = format!("{link}&x").replace("0123", "3210");
    let unknown = two.ben.signal_pack(&other).await.unwrap_err();
    assert_eq!(
        unknown.to_string(),
        "Signal does not have this sticker pack (any more)"
    );
    let before = asked(&server).await.len();
    while_locked(&two.ben, &two.room, async || {
        assert!(two.ben.signal_pack(&link).await.is_err());
        assert!(two.ben.signal_sticker(&link, 0).await.is_err());
        assert!(two.ben.bring_signal_pack(None, "", &link).await.is_err());
    })
    .await;
    assert_eq!(asked(&server).await.len(), before);
}
