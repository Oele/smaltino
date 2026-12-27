//! Packs made of pictures that another service holds (`src/stickers/mastodon.rs`,
//! `signal.rs`): the emoji of a Mastodon server, and a sticker pack of Signal's. The service
//! is a stand-in here, never a real one; the homeserver is the lab's.
//!
//! They run like the tests in `lab.rs`, when `SMALTINO_LAB_URL` is set.

use serde_json::json;
use smaltino_core::{
    App, Bringing, Callback, Error, ImagePack, PackImage, PackUse, ServerEmoji, Stopper,
    StoreConfig,
};
use wiremock::{
    Mock, MockServer, ResponseTemplate,
    matchers::{method, path},
};

mod common;
use common::{Proxy, find, lab_url, register, syncing, wait_for};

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

/// For who does not listen how far an import is.
fn quietly() -> Callback<Bringing> {
    Box::new(|_| {})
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
    let bring = async |app: &App, room: Option<&str>, title: &str, some: Vec<ServerEmoji>| {
        let stopper = Stopper::default();
        app.bring_server_emoji(room, title, &at, some, quietly(), &stopper)
            .await
    };
    let room = Some(&*two.room);
    let refused = bring(&two.ben, room, "Clay", every.clone()).await;
    assert!(matches!(refused, Err(Error::CannotAddEmoji)));
    let untitled = bring(&two.ada, room, " ", every.clone()).await;
    assert!(matches!(untitled, Err(Error::BadPackDetails)));
    assert!(bring(&two.ada, room, "Clay", vec![]).await.is_err());
    assert_eq!(asked(&server).await.len(), before);

    // The one that is gone and the one that is no picture are left out, and counted.
    let done = bring(&two.ada, room, "Clay", every.clone()).await.unwrap();
    assert_eq!((done.added, done.left_out), (3, 2));
    let packs = of_rooms(&two.ben, &two.room).await;
    assert_eq!(packs.len(), 1);
    assert_eq!(packs[0].name, "Clay");
    assert_eq!(names(&packs[0]), ["bowl", "flame", "wave"]);
    assert_eq!(credit(&two.ada, &two.room).await.as_deref(), Some(name));
    assert!(packs[0].images.iter().all(|i| i.url.starts_with("mxc://")));

    // For oneself, twice: a name is only one's.
    for expected in [vec!["bowl"], vec!["bowl", "bowl_2"]] {
        let done = bring(&two.ben, None, "", every[..1].to_vec()).await;
        let done = done.unwrap();
        assert_eq!((done.added, done.left_out), (1, 0));
        let mine = two.ben.emoticon_packs(&two.room).await.unwrap();
        let mine = mine.into_iter().find(|p| p.room_id.is_none()).unwrap();
        assert_eq!(names(&mine), expected);
        assert_eq!(mine.attribution.as_deref(), Some(name));
    }
    // Where none can be had, nothing is written.
    let none = bring(&two.ada, room, "Ash", every[2..4].to_vec()).await;
    assert!(none.is_err());
    assert_eq!(of_rooms(&two.ben, &two.room).await.len(), 1);

    let before = asked(&server).await.len();
    while_locked(&two.ben, &two.room, async || {
        let app = &two.ben;
        assert!(app.server_emoji(&at).await.is_err());
        assert!(app.server_emoji_picture(&every[0].url).await.is_err());
        assert!(bring(app, None, "", every.clone()).await.is_err());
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
    let refused = two
        .ben
        .bring_signal_pack(room, "Cups", &link, quietly(), &Stopper::default())
        .await;
    assert!(matches!(refused, Err(Error::CannotAddEmoji)));
    let done = two
        .ada
        .bring_signal_pack(room, "Cups", &link, quietly(), &Stopper::default())
        .await;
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

    let done = two
        .ben
        .bring_signal_pack(None, "", &link, quietly(), &Stopper::default())
        .await
        .unwrap();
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
        assert!(
            two.ben
                .bring_signal_pack(None, "", &link, quietly(), &Stopper::default())
                .await
                .is_err()
        );
    })
    .await;
    assert_eq!(asked(&server).await.len(), before);
}

const UPLOADS: &str = "/media/v3/upload";

/// What the user's homeserver makes of an import: one picture it does not take is left out,
/// one it asks to wait with is offered again, and where it takes none, or is gone, that is
/// said. The import says how far it is, can be stopped, and writes nothing until the end; in
/// the user's own pack it takes no picture's place, also not of one that came meanwhile; and
/// whoever stops it as the pack is written is told that this comes too late.
#[tokio::test(flavor = "multi_thread")]
#[allow(clippy::too_many_lines)]
async fn an_import_goes_on_past_a_refused_picture_and_can_be_left() {
    let Some(lab) = lab_url() else { return };
    smaltino_core::allow_plain_http(true);
    let proxy = Proxy::start(&lab);
    let dir = tempfile::tempdir().unwrap();
    let store = StoreConfig {
        base: dir.path().to_str().unwrap().to_owned(),
        key: None,
    };
    let name = format!("leave{}", common::run());
    register(&lab, &name, PASSWORD).await;
    let (ada, _rooms, mut list) = syncing(&store, proxy.url(), &name, PASSWORD).await;
    let (tablet, _tablet_rooms, _) = syncing(&store, &lab, &name, PASSWORD).await;
    let room = ada
        .create_room(Some("Kiln"), &[], false, None)
        .await
        .unwrap();
    wait_for(&mut list, "the room", |list| find(list, &room).map(|_| ())).await;

    let server = MockServer::start().await;
    let at = server.uri();
    let mut every = Vec::new();
    for n in 0..16 {
        let picture = format!("/media/p{n:02}.png");
        answers(&server, &picture, bytes(PICTURE)).await;
        every.push(ServerEmoji {
            name: format!("p{n:02}"),
            url: format!("{at}{picture}"),
        });
    }
    let bring = async |some: &[ServerEmoji]| {
        let (tell, heard) = common::collecting::<Bringing>();
        let brought = ada
            .bring_server_emoji(None, "", &at, some.to_vec(), tell, &Stopper::default())
            .await;
        let heard = heard.borrow().clone();
        assert!(heard.iter().all(|one| one.all as usize == some.len()));
        let told: Vec<u32> = heard.iter().map(|one| one.done).collect();
        (brought, told)
    };
    let refuse = |status: u16, json: serde_json::Value| json!({"action": "fail", "status": status, "json": json, "method": "POST", "path": UPLOADS});
    let once = |mut rule: serde_json::Value, times: u32| {
        rule["times"] = json!(times);
        rule
    };
    let shown = async |app: &App| {
        let packs = app.emoticon_packs(&room).await.unwrap();
        let own = packs.into_iter().find(|pack| pack.room_id.is_none());
        own.map_or_default(|pack| {
            let images = pack.images.into_iter();
            images.map(|i| (i.name, i.url)).collect::<Vec<_>>()
        })
    };
    let no = json!({"errcode": "M_FORBIDDEN", "error": "Not this one"});

    // None is taken: that is said, with the server's words, and there is no pack of nothing.
    let rule = proxy.add(&refuse(403, no.clone())).await;
    let (none, _) = bring(&every[..3]).await;
    let none = none.unwrap_err().to_string();
    assert!(none.contains("Not this one"), "{none}");
    proxy.remove(rule).await;
    assert_eq!(shown(&ada).await, []);
    // Nor is anything asked of a server that is gone for each of them.
    let gone = json!({"action": "fail", "method": "POST", "path": UPLOADS});
    let rule = proxy.add(&gone).await;
    let (none, _) = bring(&every).await;
    assert!(none.is_err());
    let asked = proxy.log(&json!({"path": UPLOADS})).await.len();
    assert!(asked < 3 + 3 * every.len(), "{asked}");
    proxy.remove(rule).await;
    assert_eq!(shown(&ada).await, []);

    // One is refused, and two are to wait.
    let wait = json!({"errcode": "M_LIMIT_EXCEEDED", "error": "Wait", "retry_after_ms": 200});
    proxy.add(&once(refuse(403, no), 1)).await;
    proxy.add(&once(refuse(429, wait), 2)).await;
    let (some, told) = bring(&every[..6]).await;
    let some = some.unwrap();
    assert_eq!((some.added, some.left_out), (5, 1));
    assert_eq!(told.len(), 7, "{told:?}");
    assert_eq!((told[0], told.iter().max()), (0, Some(&6)));
    assert_eq!(shown(&ada).await.len(), 5);

    // Meanwhile the other device adds one that has the name of one that is on its way.
    let held = json!({"action": "stall", "method": "POST", "path": UPLOADS, "times": 1});
    let late = proxy.add(&held).await;
    let already = proxy.log(&json!({"path": UPLOADS})).await.len();
    let theirs = "mxc://example.org/theirs";
    let ((some, _), ()) = tokio::join!(bring(&every[10..12]), async {
        proxy
            .wait_for(
                "an upload on its way",
                &json!({"path": UPLOADS}),
                |passed| (passed.len() > already).then_some(()),
            )
            .await;
        let image = PackImage {
            name: "p10".to_owned(),
            url: theirs.to_owned(),
            body: "theirs".to_owned(),
            mime: None,
            width: None,
            height: None,
            size: None,
        };
        tablet
            .put_in_own_pack(vec![image], None, PackUse::Both)
            .await
            .unwrap();
        proxy.remove(late).await;
    });
    assert_eq!(some.unwrap().added, 2);
    let now = shown(&ada).await;
    let named = |name: &str| {
        now.iter()
            .find(|(held, _)| held == name)
            .map(|(_, url)| &**url)
    };
    assert_eq!(named("p10"), Some(theirs));
    assert!(named("p10_2").is_some_and(|url| url != theirs), "{now:?}");
    assert!(named("p11").is_some());

    // Left halfway: nothing more is fetched or uploaded, and nothing written.
    let late = proxy
        .add(&json!({"action": "stall", "method": "POST", "path": UPLOADS}))
        .await;
    let already = proxy.log(&json!({"path": UPLOADS})).await.len();
    let stopper = Stopper::default();
    let uploads = json!({"path": UPLOADS});
    let (left, ()) = tokio::join!(
        ada.bring_server_emoji(None, "", &at, every.clone(), quietly(), &stopper),
        async {
            proxy
                .wait_for("four on their way", &uploads, |passed| {
                    (passed.len() == already + 4).then_some(())
                })
                .await;
            assert!(stopper.stop(), "in time");
        }
    );
    assert!(matches!(left, Err(Error::Stopped)));
    let fetched = server.received_requests().await.unwrap().len();
    proxy.remove(late).await;
    tokio::time::sleep(std::time::Duration::from_secs(1)).await;
    assert_eq!(server.received_requests().await.unwrap().len(), fetched);
    assert_eq!(
        proxy.log(&json!({"path": UPLOADS})).await.len(),
        already + 4
    );
    assert_eq!(shown(&ada).await, now);

    // Left with the last picture there, while the pack is written: that is said to come too
    // late, and all of it is there.
    let writing = json!({"method": "PUT", "path": "/state/"});
    let already = proxy.log(&writing).await.len();
    let mut held = writing.clone();
    held["action"] = json!("stall");
    let late = proxy.add(&held).await;
    let stopper = Stopper::default();
    let (done, ()) = tokio::join!(
        ada.bring_server_emoji(None, "", &at, every[12..14].to_vec(), quietly(), &stopper),
        async {
            proxy
                .wait_for("the pack on its way", &writing, |passed| {
                    (passed.len() > already).then_some(())
                })
                .await;
            assert!(!stopper.stop(), "too late");
            proxy.remove(late).await;
        }
    );
    assert_eq!(done.unwrap().added, 2);
    assert_eq!(shown(&ada).await.len(), now.len() + 2);

    // Signed out: said at once, not told for each picture.
    let out = json!({"errcode": "M_UNKNOWN_TOKEN", "error": "Unknown token"});
    proxy.add(&refuse(401, out)).await;
    let already = proxy.log(&json!({"path": UPLOADS})).await.len();
    let (none, _) = bring(&every).await;
    assert!(none.is_err());
    let asked = proxy.log(&json!({"path": UPLOADS})).await.len() - already;
    assert!(asked <= 8, "{asked}");
}
