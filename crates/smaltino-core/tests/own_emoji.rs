//! The user's own emoji and stickers, and the room they are kept in (`src/stickers/own.rs`):
//! the move from the account's data, and what comes of it when it stops halfway, when two
//! devices do it, when an older version or another app writes beside it, and when the server
//! has no room for it.
//!
//! They run like the tests in `lab.rs`, when `SMALTINO_LAB_URL` is set. What the server keeps
//! is read over the plain API, as another app would.

use std::{collections::BTreeSet, time::Duration};

use matrix_sdk::ruma::RoomId;
use reqwest::Method;
use serde_json::{Value, json};
use smaltino_core::{
    App, Error, ImagePack, PackImage, PackUse, RoomListFilter, RoomListHandle, RoomSummary,
    StoreConfig,
};
use tokio::sync::watch;

mod common;
use common::{Proxy, api_login, channel, find, lab_url, register, syncing, wait_for};

const PASSWORD: &str = "own-secret-1";
const PICTURE: &[u8] = include_bytes!("../../../tests/fixtures/picture.png");

const ROOM_TYPE: &str = "net.oele.smaltino.own_emoji";
const LASTING: &str = "m.room.image_pack";
const BEFORE: &str = "im.ponies.room_emotes";
const EVERYWHERE: &str = "m.image_pack.rooms";
const EVERYWHERE_BEFORE: &str = "im.ponies.emote_rooms";
const OLD: &str = "im.ponies.user_emotes";

/// The plain API, with a token of the account's that belongs to no app.
struct Api {
    http: reqwest::Client,
    lab: String,
    token: String,
    me: String,
}

impl Api {
    async fn call(&self, method: Method, path: &str, body: Option<&Value>) -> (u16, Value) {
        let mut request = self
            .http
            .request(method, format!("{}/_matrix/client/v3/{path}", self.lab))
            .bearer_auth(&self.token);
        if let Some(body) = body {
            request = request.json(body);
        }
        let answer = request.send().await.expect("lab server reachable");
        let status = answer.status().as_u16();
        (status, answer.json().await.expect("a JSON response"))
    }

    async fn get(&self, path: &str) -> Value {
        self.call(Method::GET, path, None).await.1
    }

    async fn send(&self, method: Method, path: &str, body: &Value) -> Value {
        let (status, answer) = self.call(method, path, Some(body)).await;
        assert_eq!(status, 200, "{path}: {answer}");
        answer
    }

    async fn kept(&self, kind: &str) -> Value {
        self.get(&format!("user/{}/account_data/{kind}", self.me))
            .await
    }

    async fn keep(&self, kind: &str, content: &Value) {
        let path = format!("user/{}/account_data/{kind}", self.me);
        self.send(Method::PUT, &path, content).await;
    }

    async fn joined(&self) -> BTreeSet<String> {
        let answer = self.get("joined_rooms").await;
        let rooms = answer["joined_rooms"].as_array().unwrap();
        rooms
            .iter()
            .map(|id| id.as_str().unwrap().to_owned())
            .collect()
    }

    async fn create(&self, request: &Value) -> String {
        let made = self.send(Method::POST, "createRoom", request).await;
        made["room_id"].as_str().unwrap().to_owned()
    }

    async fn state(&self, room: &str) -> Vec<Value> {
        let state = self.get(&format!("rooms/{room}/state")).await;
        state
            .as_array()
            .unwrap_or_else(|| panic!("the state of {room}: {state}"))
            .clone()
    }

    async fn write(&self, room: &str, kind: &str, key: &str, content: &Value) {
        let path = format!("rooms/{room}/state/{kind}/{key}");
        self.send(Method::PUT, &path, content).await;
    }

    /// The rooms for one's own emoji that the account is in.
    async fn own_rooms(&self) -> Vec<String> {
        let mut own = Vec::new();
        for room in self.joined().await {
            let state = self.state(&room).await;
            if state
                .iter()
                .any(|e| e["type"] == "m.room.create" && e["content"]["type"] == ROOM_TYPE)
            {
                own.push(room);
            }
        }
        own
    }

    /// Every picture that the server has of the user's own, as name and address: in the rooms
    /// under the name that lasts, and in the account's data.
    async fn everything(&self) -> BTreeSet<String> {
        let mut found = BTreeSet::new();
        for room in self.own_rooms().await {
            for event in &self.state(&room).await {
                if event["type"] == LASTING {
                    found.extend(addresses(&event["content"]));
                }
            }
        }
        found.extend(addresses(&self.kept(OLD).await));
        found
    }
}

/// The addresses of the pictures in a pack.
fn addresses(content: &Value) -> Vec<String> {
    let images = content["images"].as_object();
    images
        .into_iter()
        .flat_map(|images| images.values())
        .filter_map(|image| Some(image["url"].as_str()?.to_owned()))
        .collect()
}

/// The packs of a room under one of the two names, by key.
fn packs(state: &[Value], kind: &str) -> serde_json::Map<String, Value> {
    state
        .iter()
        .filter(|event| event["type"] == kind)
        .map(|event| {
            let mut content = event["content"].clone();
            // (What this app notes of its own writing.)
            let whole = content.as_object_mut().unwrap();
            whole.remove("net.oele.smaltino.copy");
            whole.remove("net.oele.smaltino.after");
            (event["state_key"].as_str().unwrap().to_owned(), content)
        })
        .collect()
}

/// Someone with an app, and a room to open the picker in.
struct One {
    name: String,
    api: Api,
    app: App,
    list: watch::Receiver<Vec<RoomSummary>>,
    room: String,
    store: StoreConfig,
    _running: (RoomListHandle, tempfile::TempDir),
}

/// `through`: where the app reaches the server, if not at the lab's own address.
async fn one(lab: &str, name: &str, through: Option<&str>, old: Option<&Value>) -> One {
    let dir = tempfile::tempdir().unwrap();
    let store = StoreConfig {
        base: dir.path().to_str().unwrap().to_owned(),
        key: None,
    };
    let name = format!("own{name}{}", common::run());
    let me = register(lab, &name, PASSWORD).await.to_string();
    let api = Api {
        http: reqwest::Client::new(),
        lab: lab.to_owned(),
        token: api_login(lab, &name, PASSWORD).await,
        me,
    };
    if let Some(old) = old {
        api.keep(OLD, old).await;
    }
    let room = api
        .create(&json!({"name": "Kiln", "preset": "private_chat"}))
        .await;
    let (app, handle, mut list) = syncing(&store, through.unwrap_or(lab), &name, PASSWORD).await;
    wait_for(&mut list, "the room", |rooms| {
        find(rooms, &room).map(|_| ())
    })
    .await;
    One {
        name,
        api,
        app,
        list,
        room,
        store,
        _running: (handle, dir),
    }
}

/// A picture as it stands in a pack. (Its address leads nowhere, but for an export.)
fn image(name: &str) -> PackImage {
    PackImage {
        name: name.to_owned(),
        url: format!("mxc://example.org/{name}"),
        body: name.to_owned(),
        mime: Some("image/png".to_owned()),
        width: Some(2),
        height: Some(2),
        size: Some(10),
    }
}

fn entry(name: &str) -> Value {
    json!({"url": format!("mxc://example.org/{name}"), "body": name,
           "info": {"mimetype": "image/png", "w": 2, "h": 2, "size": 10}})
}

/// An old pack as a version of before the move wrote it: each picture for both uses.
fn old_pack(names: &[&str]) -> Value {
    let images: serde_json::Map<String, Value> = names
        .iter()
        .map(|name| ((*name).to_owned(), entry(name)))
        .collect();
    json!({"pack": {}, "images": images})
}

fn names(pack: &ImagePack) -> Vec<&str> {
    pack.images.iter().map(|image| &*image.name).collect()
}

impl One {
    /// The own pack as the pickers of emoji and of stickers have it, and that nothing of it
    /// stands in another pack.
    async fn shown(&self) -> (Vec<String>, Vec<String>) {
        let mut both = Vec::new();
        for packs in [
            self.app.emoticon_packs(&self.room).await.unwrap(),
            self.app.image_packs(&self.room).await.unwrap(),
        ] {
            let (own, others): (Vec<_>, Vec<_>) =
                packs.into_iter().partition(|pack| pack.room_id.is_none());
            assert!(own.len() <= 1, "{own:?}");
            assert!(
                others.iter().all(|pack| pack.images.is_empty()),
                "{others:?}"
            );
            let shown: Vec<String> = own.iter().flat_map(names).map(str::to_owned).collect();
            let once: BTreeSet<&String> = shown.iter().collect();
            assert_eq!(once.len(), shown.len(), "{shown:?}");
            both.push(shown);
        }
        let stickers = both.pop().unwrap();
        (both.pop().unwrap(), stickers)
    }

    /// Waits until the picker of emoji has these, whose changes were made elsewhere.
    async fn shows(&self, what: &str, wanted: &[&str]) {
        for _ in 0..200 {
            if self.shown().await.0 == wanted {
                return;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        panic!("{what}: {wanted:?}, not {:?}", self.shown().await.0);
    }

    async fn put(&self, name: &str) -> Result<(), Error> {
        self.app
            .put_in_own_pack(vec![image(name)], None, PackUse::Both)
            .await
    }

    /// That all is where it belongs: one room with these under both names, switched on under
    /// both, and nothing left in the old place.
    async fn settled(&self, wanted: &[&str]) -> String {
        let rooms = self.api.own_rooms().await;
        assert_eq!(rooms.len(), 1, "{rooms:?}");
        let state = self.api.state(&rooms[0]).await;
        let (lasting, copies) = (packs(&state, LASTING), packs(&state, BEFORE));
        assert_eq!(lasting, copies);
        let held: BTreeSet<&String> = lasting
            .values()
            .filter_map(|pack| pack["images"].as_object())
            .flat_map(serde_json::Map::keys)
            .collect();
        assert_eq!(
            held,
            wanted
                .iter()
                .map(|n| (*n).to_owned())
                .collect::<Vec<_>>()
                .iter()
                .collect()
        );
        for kind in [EVERYWHERE, EVERYWHERE_BEFORE] {
            let on = self.api.kept(kind).await["rooms"].clone();
            assert_eq!(on.as_object().unwrap().len(), 1, "{kind}: {on}");
            for (key, pack) in &lasting {
                let filled = pack["images"].as_object().is_some_and(|i| !i.is_empty());
                assert!(
                    !filled || on[&rooms[0]][key].is_object(),
                    "{kind}, {key}: {on}"
                );
            }
        }
        assert_eq!(addresses(&self.api.kept(OLD).await), Vec::<String>::new());
        rooms.into_iter().next().unwrap()
    }
}

/// The old pack is moved by the first change to it, whole, and by nothing else; what the apps
/// show of it stays the same, and the room is in none of their lists.
#[tokio::test(flavor = "multi_thread")]
#[allow(clippy::too_many_lines)]
async fn the_old_pack_moves_to_a_room_with_the_first_change() {
    let Some(lab) = lab_url() else { return };
    let mut old = old_pack(&["cup", "kiln"]);
    old["pack"] = json!({"display_name": "Tools", "attribution": "Ada"});
    old["images"]["wheel"] = entry("wheel");
    old["images"]["wheel"]["usage"] = json!(["emoticon"]);
    old["images"]["glaze"] = entry("glaze");
    old["images"]["glaze"]["usage"] = json!(["sticker"]);
    // (No picture that this app knows: it is for the app that wrote it to know.)
    old["images"]["odd"] = json!({"file": {"v": "v2"}});
    let mut ada = one(&lab, "move", None, Some(&old)).await;
    let texts = |names: &[&str]| -> Vec<String> { names.iter().map(|n| (*n).to_owned()).collect() };
    ada.shows("the old pack", &["cup", "kiln", "wheel"]).await;

    // Shown as ever, and not moved by being shown.
    let before = (
        texts(&["cup", "kiln", "wheel"]),
        texts(&["cup", "glaze", "kiln"]),
    );
    assert_eq!(ada.shown().await, before);
    assert_eq!(ada.api.own_rooms().await, Vec::<String>::new());
    assert_eq!(ada.api.kept(OLD).await, old);

    ada.app
        .put_in_own_pack(vec![image("clay")], Some("Ben"), PackUse::Emoji)
        .await
        .unwrap();
    let after = (
        texts(&["clay", "cup", "kiln", "wheel"]),
        texts(&["cup", "glaze", "kiln"]),
    );
    assert_eq!(ada.shown().await, after);
    let own = ada
        .settled(&["clay", "cup", "glaze", "kiln", "wheel"])
        .await;
    assert_eq!(
        ada.api.kept(OLD).await["images"],
        json!({"odd": {"file": {"v": "v2"}}})
    );

    // The room as another app sees it: private, named, saying what it is for, and with a pack
    // for each use, since that is where Matrix has the use.
    let state = ada.api.state(&own).await;
    let content = |kind: &str| {
        let found = state.iter().find(|event| event["type"] == kind);
        found.map_or(Value::Null, |event| event["content"].clone())
    };
    assert_eq!(content("m.room.name")["name"], "My emoji");
    assert!(
        content("m.room.topic")["topic"]
            .as_str()
            .unwrap()
            .contains("your own emoji")
    );
    assert_eq!(content("m.room.join_rules")["join_rule"], "invite");
    assert_eq!(
        content("m.room.history_visibility")["history_visibility"],
        "joined"
    );
    assert_ne!(content("m.room.guest_access")["guest_access"], "can_join");
    assert_eq!(
        state
            .iter()
            .filter(|e| e["type"] == "m.room.member")
            .count(),
        1
    );
    let made = packs(&state, LASTING);
    assert_eq!(
        made.keys().collect::<Vec<_>>(),
        ["emoji", "emoji-and-stickers", "stickers"]
    );
    assert_eq!(made["emoji"]["pack"]["usage"], json!(["emoticon"]));
    assert_eq!(made["stickers"]["pack"]["usage"], json!(["sticker"]));
    assert_eq!(made["emoji"]["pack"]["attribution"], "Ada, Ben");
    assert_eq!(made["emoji"]["pack"]["display_name"], "Tools");

    // In none of the lists: not with a filter, a word of its name, or by its ID, not among the
    // people parental control can allow, and not in a space that another app put it in.
    let space = ada
        .api
        .create(&json!({"name": "Studio", "creation_content": {"type": "m.space"}}))
        .await;
    let server = ada.api.me.split_once(':').unwrap().1.to_owned();
    for child in [&own, &ada.room] {
        ada.api
            .write(&space, "m.space.child", child, &json!({"via": [server]}))
            .await;
    }
    wait_for(&mut ada.list, "the space", |rooms| {
        find(rooms, &space).map(|_| ())
    })
    .await;
    assert!(find(&ada.list.borrow(), &own).is_none());
    for (filters, ids, word) in [
        (vec![], Some(vec![own.clone(), ada.room.clone()]), ""),
        (vec![RoomListFilter::Rooms], None, ""),
        (vec![], Some(vec![own.clone(), ada.room.clone()]), "i"),
    ] {
        let (told, mut rooms) = channel::<Vec<RoomSummary>>();
        let _handle = ada.app.subscribe_filtered_rooms(
            filters,
            ids,
            word,
            Box::new(move |list| told(list.rooms)),
        );
        let listed = wait_for(&mut rooms, "the filtered list", |rooms| {
            find(rooms, &ada.room).map(|_| rooms.clone())
        })
        .await;
        assert!(find(&listed, &own).is_none());
    }
    let in_space: Vec<_> = ada.app.space_rooms(&space).await.unwrap();
    assert_eq!(
        in_space.iter().map(|room| &room.id).collect::<Vec<_>>(),
        [&ada.room]
    );
    let home = ada.app.space_home(&space, None).await.unwrap();
    assert_eq!(
        home.rooms.iter().map(|room| &room.id).collect::<Vec<_>>(),
        [&ada.room]
    );
    let leaving = ada.app.space_leaving(&space).await.unwrap();
    assert!(leaving.rooms.iter().all(|room| room.id != own));

    // From here on it is changed where it is.
    ada.app.remove_from_own_pack("cup").await.unwrap();
    assert!(matches!(
        ada.app.remove_from_own_pack("cup").await,
        Err(Error::NoSuchPack)
    ));
    assert_eq!(ada.settled(&["clay", "glaze", "kiln", "wheel"]).await, own);
    for name in ["clay", "glaze", "kiln", "wheel"] {
        ada.app.remove_from_own_pack(name).await.unwrap();
    }
    assert_eq!(ada.shown().await, (vec![], vec![]));
    assert_eq!(ada.settled(&[]).await, own);
}

/// Who has no pack of their own gets a room with the first picture, not before; a picture taken
/// out of the old place that was the last one needs none.
#[tokio::test(flavor = "multi_thread")]
async fn there_is_no_room_before_there_is_a_picture_for_it() {
    let Some(lab) = lab_url() else { return };
    let ada = one(&lab, "first", None, Some(&old_pack(&["cup"]))).await;
    ada.shows("the old pack", &["cup"]).await;
    ada.app.remove_from_own_pack("cup").await.unwrap();
    assert_eq!(ada.shown().await, (vec![], vec![]));
    assert_eq!(ada.api.own_rooms().await, Vec::<String>::new());
    // (A server may forget what was emptied.)
    let old = ada.api.kept(OLD).await;
    assert!(old == json!({}) || old["errcode"] == "M_NOT_FOUND", "{old}");
    ada.put("wave").await.unwrap();
    ada.settled(&["wave"]).await;
}

/// The move stopped at each of its steps by a server that refuses there: what the user asked
/// is done, nothing is lost, nothing is told twice, and the next change finishes the move.
#[tokio::test(flavor = "multi_thread")]
async fn a_move_that_stops_anywhere_loses_nothing_and_goes_on() {
    let Some(lab) = lab_url() else { return };
    let no = json!({"errcode": "M_FORBIDDEN", "error": "Not now"});
    let refuse = |method: &str, path: &str| json!({"action": "fail", "status": 403, "json": no, "method": method, "path": path});
    let steps = [
        ("the room is not made", refuse("POST", "/createRoom")),
        (
            "the room is made, and its answer lost",
            json!({"action": "drop", "method": "POST", "path": "/createRoom", "times": 1}),
        ),
        (
            "it cannot be read back",
            refuse("GET", "/rooms/[^/]+/state$"),
        ),
        (
            "it is not switched on",
            refuse("PUT", "/account_data/m.image_pack.rooms"),
        ),
        (
            "nor under the old name",
            refuse("PUT", "/account_data/im.ponies.emote_rooms"),
        ),
        (
            "the old place is not emptied",
            refuse("PUT", "/account_data/im.ponies.user_emotes"),
        ),
    ];
    for (n, (what, rule)) in steps.into_iter().enumerate() {
        eprintln!("== {what}");
        let started = std::time::Instant::now();
        let proxy = Proxy::start(&lab);
        let old = old_pack(&["cup", "kiln"]);
        let ada = one(&lab, &format!("stop{n}"), Some(proxy.url()), Some(&old)).await;
        let stopped = proxy.add(&rule).await;
        // (Where the old place cannot be written either, there is nowhere to keep it: only then
        // is it said.)
        ada.put("wave")
            .await
            .unwrap_or_else(|e| panic!("{what}: {e}"));
        let all: BTreeSet<String> = ["cup", "kiln", "wave"]
            .iter()
            .map(|name| format!("mxc://example.org/{name}"))
            .collect();
        assert_eq!(ada.api.everything().await, all, "{what}");
        assert_ne!(
            addresses(&ada.api.kept(OLD).await).len(),
            0,
            "{what}: not finished yet"
        );
        proxy.remove(stopped).await;
        ada.shows(what, &["cup", "kiln", "wave"]).await;

        // One that is taken out is gone, or the user hears that it is not.
        let stopped = proxy.add(&rule).await;
        let removed = ada.app.remove_from_own_pack("cup").await;
        eprintln!("{:?}, taken out: {removed:?}", started.elapsed());
        proxy.remove(stopped).await;
        let has_cup = ada.shown().await.0.contains(&"cup".to_owned());
        assert_eq!(has_cup, removed.is_err(), "{what}: {removed:?}");
        if has_cup {
            ada.app.remove_from_own_pack("cup").await.unwrap();
        }
        ada.put("clay").await.unwrap();
        ada.settled(&["clay", "kiln", "wave"]).await;
        ada.shows(what, &["clay", "kiln", "wave"]).await;
    }
}

/// A picture that cannot be written is one that was not added, and that is said.
#[tokio::test(flavor = "multi_thread")]
async fn what_the_room_does_not_take_is_said() {
    let Some(lab) = lab_url() else { return };
    let proxy = Proxy::start(&lab);
    let ada = one(&lab, "said", Some(proxy.url()), None).await;
    ada.put("cup").await.unwrap();
    let refused = proxy
        .add(&json!({"action": "fail", "status": 403, "method": "PUT", "path": "/state/m.room.image_pack",
                     "json": {"errcode": "M_FORBIDDEN", "error": "Not now"}}))
        .await;
    assert!(ada.put("kiln").await.is_err());
    assert_eq!(ada.shown().await.0, ["cup"]);
    proxy.remove(refused).await;
    // The copy alone failing is not the user's to hear: the next change writes it.
    let refused = proxy
        .add(
            &json!({"action": "fail", "status": 403, "method": "PUT", "path": "/state/im.ponies",
                     "json": {"errcode": "M_FORBIDDEN", "error": "Not now"}}),
        )
        .await;
    ada.put("kiln").await.unwrap();
    proxy.remove(refused).await;
    ada.put("wheel").await.unwrap();
    ada.settled(&["cup", "kiln", "wheel"]).await;

    // Opening the picker asks for the room that is open, and for nothing of the own pack.
    let asked = proxy.log(&json!({"path": "/(rooms|account_data)"})).await;
    let last = asked.last().map_or(0, |passed| passed.id);
    ada.app.emoticon_packs(&ada.room).await.unwrap();
    let asked = proxy
        .log_settled(&json!({"path": "/(rooms|account_data)", "since": last}))
        .await;
    let paths: Vec<_> = asked.iter().map(|passed| &*passed.path).collect();
    assert_eq!(paths.len(), 1, "{paths:?}");
    assert!(paths[0].ends_with("/state"), "{paths:?}");
    // And without a connection it is there all the same.
    let gone = proxy.add(&json!({"action": "drop"})).await;
    let asked = std::time::Instant::now();
    assert_eq!(ada.shown().await.0, ["cup", "kiln", "wheel"]);
    eprintln!("both pickers without a connection: {:?}", asked.elapsed());
    proxy.remove(gone).await;
}

/// A server, or parental control, that allows no room: the pack stays where it was, and the
/// user hears of it only once it is full.
#[tokio::test(flavor = "multi_thread")]
async fn without_a_room_the_pack_stays_with_the_account() {
    let Some(lab) = lab_url() else { return };
    let proxy = Proxy::start(&lab);
    let ada = one(
        &lab,
        "refused",
        Some(proxy.url()),
        Some(&old_pack(&["cup"])),
    )
    .await;
    let refused = proxy
        .add(
            &json!({"action": "fail", "status": 403, "method": "POST", "path": "/createRoom",
                     "json": {"errcode": "M_FORBIDDEN", "error": "You may not create rooms"}}),
        )
        .await;
    ada.put("kiln").await.unwrap();
    ada.app.remove_from_own_pack("cup").await.unwrap();
    assert_eq!(ada.shown().await.0, ["kiln"]);
    assert_eq!(
        addresses(&ada.api.kept(OLD).await),
        ["mxc://example.org/kiln"]
    );
    let many = |n: usize| {
        (0..n)
            .map(|i| image(&format!("p{i:04}")))
            .collect::<Vec<_>>()
    };
    let full = ada
        .app
        .put_in_own_pack(many(700), None, PackUse::Both)
        .await;
    assert!(matches!(full, Err(Error::OwnPackFull)), "{full:?}");
    assert_eq!(ada.shown().await.0, ["kiln"]);
    proxy.remove(refused).await;

    // While parental control holds no room is asked for at all.
    ada.app.set_parental_code("12345").await.unwrap();
    ada.app
        .set_parental(true, vec![ada.room.clone()], vec![])
        .await
        .unwrap();
    ada.app.lock_parental();
    let asked = proxy.log(&json!({"path": "/createRoom"})).await.len();
    ada.put("wheel").await.unwrap();
    assert_eq!(
        proxy.log(&json!({"path": "/createRoom"})).await.len(),
        asked
    );
    assert_eq!(ada.shown().await.0, ["kiln", "wheel"]);
    assert_eq!(ada.api.own_rooms().await, Vec::<String>::new());
    // Opened, the next change moves it; and in its room it can be changed while it holds, as
    // before: it reaches nobody.
    ada.app.unlock_parental("12345").unwrap();
    ada.put("cup").await.unwrap();
    ada.settled(&["cup", "kiln", "wheel"]).await;
    ada.app.lock_parental();
    ada.app.remove_from_own_pack("wheel").await.unwrap();
    assert_eq!(ada.shown().await.0, ["cup", "kiln"]);
    ada.settled(&["cup", "kiln"]).await;
}

/// Two devices that each make a room at the same moment: both show all of it once, and the
/// next change on either leaves one room with everything.
#[tokio::test(flavor = "multi_thread")]
async fn two_devices_that_each_make_a_room_end_with_one() {
    let Some(lab) = lab_url() else { return };
    let ada = one(&lab, "two", None, Some(&old_pack(&["cup"]))).await;
    let (tablet, _handle, mut list) = syncing(&ada.store, &lab, &ada.name, PASSWORD).await;
    wait_for(&mut list, "the room", |rooms| {
        find(rooms, &ada.room).map(|_| ())
    })
    .await;
    let from = |name: &str| (vec![image(name)], PackUse::Both);
    let ((a, a_use), (b, b_use)) = (from("kiln"), from("wheel"));
    let (first, second) = tokio::join!(
        ada.app.put_in_own_pack(a, None, a_use),
        tablet.put_in_own_pack(b, None, b_use),
    );
    first.unwrap();
    second.unwrap();
    ada.shows("both devices' pictures", &["cup", "kiln", "wheel"])
        .await;
    let made = ada.api.own_rooms().await.len();
    eprintln!("rooms made: {made}");
    assert!((1..=2).contains(&made));

    // However that went, one more that a third device made, later: its pictures are shown too,
    // under a name of their own where the name is taken, and it is not the one that stays.
    let kept = ada.api.own_rooms().await;
    let mut theirs = old_pack(&["clay"]);
    theirs["images"]["cup"] = entry("other_cup");
    let late = ada
        .api
        .create(&json!({
            "preset": "private_chat", "name": "My emoji", "creation_content": {"type": ROOM_TYPE},
            "initial_state": [{"type": LASTING, "state_key": "emoji-and-stickers", "content": theirs}],
        }))
        .await;
    let mut on = ada.api.kept(EVERYWHERE).await;
    on["rooms"][&late] = json!({"emoji-and-stickers": {}});
    ada.api.keep(EVERYWHERE, &on).await;
    let all = ["clay", "cup", "cup_2", "kiln", "wheel"];
    ada.shows("the late room's pictures", &all).await;

    // The tablet finishes it, and the first device sees it without doing a thing.
    for _ in 0..100 {
        let packs = tablet.emoticon_packs(&ada.room).await.unwrap();
        if names(&packs[0]) == all {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    tablet
        .put_in_own_pack(vec![image("oven")], None, PackUse::Both)
        .await
        .unwrap();
    let left = ada
        .settled(&["clay", "cup", "cup_2", "kiln", "oven", "wheel"])
        .await;
    assert!(kept.contains(&left) && left != late);
    ada.shows(
        "one room",
        &["clay", "cup", "cup_2", "kiln", "oven", "wheel"],
    )
    .await;
    assert!(
        ada.app
            .left_rooms()
            .await
            .unwrap()
            .iter()
            .all(|room| room.room_id != late)
    );
    assert!(find(&ada.list.borrow(), &late).is_none());

    // A device signed in a moment ago, which knows no rooms yet, makes no room either.
    let (new, _handle, _list) = syncing(&ada.store, &lab, &ada.name, PASSWORD).await;
    new.put_in_own_pack(vec![image("sieve")], None, PackUse::Both)
        .await
        .unwrap();
    let all = ["clay", "cup", "cup_2", "kiln", "oven", "sieve", "wheel"];
    assert_eq!(ada.settled(&all).await, left);
}

/// An older version of this app, and an app that knows only the names of before, go on beside
/// it: what they add comes along with the next change, and what is taken out stays out.
#[tokio::test(flavor = "multi_thread")]
async fn older_versions_and_other_apps_write_beside_it() {
    let Some(lab) = lab_url() else { return };
    let ada = one(&lab, "beside", None, None).await;
    ada.put("cup").await.unwrap();
    ada.put("kiln").await.unwrap();
    let own = ada.settled(&["cup", "kiln"]).await;
    let key = "emoji-and-stickers";
    let pack = async || packs(&ada.api.state(&own).await, LASTING)[key].clone();

    // An older version writes to the account's data: shown at once, and moved with the next.
    ada.api.keep(OLD, &old_pack(&["wheel"])).await;
    ada.shows("the older version's", &["cup", "kiln", "wheel"])
        .await;
    ada.put("clay").await.unwrap();
    ada.settled(&["clay", "cup", "kiln", "wheel"]).await;

    // It takes one out of the room's pack, which it shows as any other, under the name that
    // lasts alone: the copy does not bring it back.
    let mut less = pack().await;
    less["images"].as_object_mut().unwrap().remove("kiln");
    ada.api.write(&own, LASTING, key, &less).await;
    ada.shows("without the one taken out", &["clay", "cup", "wheel"])
        .await;
    ada.put("oven").await.unwrap();
    ada.settled(&["clay", "cup", "oven", "wheel"]).await;

    // An app of before the lasting names adds to the copy, and makes a pack of its own.
    let mut copy = pack().await;
    copy["images"]["glaze"] = entry("glaze");
    ada.api.write(&own, BEFORE, key, &copy).await;
    ada.api
        .write(&own, BEFORE, "theirs", &old_pack(&["sieve"]))
        .await;
    ada.put("apron").await.unwrap();
    let all = ["apron", "clay", "cup", "glaze", "oven", "sieve", "wheel"];
    ada.settled(&all).await;
    assert_eq!(ada.shown().await.0, all);
    // Taken out here, neither comes back.
    ada.app.remove_from_own_pack("glaze").await.unwrap();
    ada.app.remove_from_own_pack("sieve").await.unwrap();
    ada.put("glove").await.unwrap();
    ada.settled(&["apron", "clay", "cup", "glove", "oven", "wheel"])
        .await;
}

const PACKS_WRITTEN: &str = "/rooms/[^/]+/state/m.room.image_pack/";

/// Waits until a rule of the proxy's keeps a request waiting.
async fn kept_waiting(proxy: &Proxy, what: &str, method: &str, path: &str) {
    let query = json!({"method": method, "path": path});
    proxy
        .wait_for(what, &query, |passed| {
            let last = passed.last()?;
            (last.state != "done" && last.state != "gone").then_some(())
        })
        .await;
}

/// On a device that was signed in a moment ago the room of the own emoji can come by sync while
/// the server is being asked for it: then too it is the room that is written to, and no second one
/// is made.
#[tokio::test(flavor = "multi_thread")]
async fn a_room_that_comes_while_it_is_looked_for_is_not_missed() {
    let Some(lab) = lab_url() else { return };
    let ada = one(&lab, "meets", None, None).await;
    let clay = vec![image("clay")];
    let put = ada.app.put_in_own_pack(clay, None, PackUse::Both).await;
    put.unwrap();
    let own = ada.settled(&["clay"]).await;

    let proxy = Proxy::start(&lab);
    let coming = proxy
        .add(&json!({"action": "hold", "path": "/sync", "response": ROOM_TYPE}))
        .await;
    let (tablet, _handle, _list) = syncing(&ada.store, proxy.url(), &ada.name, PASSWORD).await;
    let own_id = <&matrix_sdk::ruma::RoomId>::try_from(own.as_str()).unwrap();
    assert!(tablet.client().get_room(own_id).is_none());
    let on_the_list = format!("/account_data/{EVERYWHERE}$");
    let answer = proxy
        .add(&json!({"action": "hold", "method": "GET", "path": on_the_list}))
        .await;
    let (put, ()) = tokio::join!(
        tablet.put_in_own_pack(vec![image("wheel")], None, PackUse::Both),
        async {
            kept_waiting(&proxy, "the list of rooms", "GET", &on_the_list).await;
            proxy.remove(coming).await;
            let has_come = || {
                let room = tablet.client().get_room(own_id);
                room.is_some_and(|room| room.room_type().is_some())
            };
            for _ in 0..200 {
                if has_come() {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
            assert!(has_come(), "sync does not bring the room");
            proxy.remove(answer).await;
        }
    );
    put.unwrap();
    assert_eq!(ada.settled(&["clay", "wheel"]).await, own);
}

/// Two devices that write the same pack at the same moment: Matrix keeps what came last, and
/// each had read what was there before the other's. Both changes stand, whichever came last,
/// and also what was taken out.
#[tokio::test(flavor = "multi_thread")]
async fn two_devices_that_write_the_same_pack_both_have_their_way() {
    let Some(lab) = lab_url() else { return };
    let proxy = Proxy::start(&lab);
    let ada = one(&lab, "same", Some(proxy.url()), None).await;
    ada.app
        .put_in_own_pack(
            ["clay", "cup", "glaze"].map(image).to_vec(),
            None,
            PackUse::Both,
        )
        .await
        .unwrap();
    let own = ada.settled(&["clay", "cup", "glaze"]).await;
    let (tablet, _handle, _list) = syncing(&ada.store, &lab, &ada.name, PASSWORD).await;

    // The first device has read the pack, and what it writes comes after all that the tablet
    // did meanwhile: over it.
    let rule = json!({"action": "stall", "method": "PUT", "path": PACKS_WRITTEN, "times": 1});
    for (mine, theirs, left) in [
        (
            Change::Put("kiln"),
            Change::Put("wheel"),
            &["clay", "cup", "glaze", "kiln", "wheel"][..],
        ),
        (
            Change::Remove("cup"),
            Change::Put("oven"),
            &["clay", "glaze", "kiln", "oven", "wheel"],
        ),
        (
            Change::Put("sieve"),
            Change::Remove("clay"),
            &["glaze", "kiln", "oven", "sieve", "wheel"],
        ),
        (
            Change::Remove("glaze"),
            Change::Remove("oven"),
            &["kiln", "sieve", "wheel"],
        ),
    ] {
        let late = proxy.add(&rule).await;
        let ((), mine) = tokio::join!(
            async {
                kept_waiting(&proxy, "the pack on its way", "PUT", PACKS_WRITTEN).await;
                theirs.on(&tablet).await.unwrap();
                proxy.remove(late).await;
            },
            mine.on(&ada.app)
        );
        mine.unwrap();
        ada.settled(left).await;
    }
    ada.shows("both devices' changes", &["kiln", "sieve", "wheel"])
        .await;

    // An app that looks at nothing writes over it, before this one has looked: once more.
    let before = packs(&ada.api.state(&own).await, LASTING)["emoji-and-stickers"].clone();
    let mut theirs = before.clone();
    theirs["images"]["apron"] = entry("apron");
    let answered = proxy
        .add(&json!({"action": "hold", "method": "PUT", "path": PACKS_WRITTEN, "times": 1}))
        .await;
    let (mine, ()) = tokio::join!(ada.put("bowl"), async {
        kept_waiting(&proxy, "the pack written", "PUT", PACKS_WRITTEN).await;
        for _ in 0..100 {
            let all = ada.api.everything().await;
            if all.contains("mxc://example.org/bowl") {
                break;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        ada.api
            .write(&own, LASTING, "emoji-and-stickers", &theirs)
            .await;
        proxy.remove(answered).await;
    });
    mine.unwrap();
    ada.settled(&["apron", "bowl", "kiln", "sieve", "wheel"])
        .await;

    // One that never stands is one that was not added, and that is said.
    let lost = proxy
        .add(&json!({"action": "answer", "json": {"event_id": "$nowhere"}, "method": "PUT", "path": PACKS_WRITTEN}))
        .await;
    let never = ada.put("glove").await;
    assert!(matches!(never, Err(Error::OwnPackBusy)), "{never:?}");
    proxy.remove(lost).await;
    ada.shows(
        "nothing of that",
        &["apron", "bowl", "kiln", "sieve", "wheel"],
    )
    .await;
}

enum Change<'a> {
    Put(&'a str),
    Remove(&'a str),
}

impl Change<'_> {
    async fn on(&self, app: &App) -> Result<(), Error> {
        match self {
            Self::Put(name) => {
                app.put_in_own_pack(vec![image(name)], None, PackUse::Both)
                    .await
            }
            Self::Remove(name) => app.remove_from_own_pack(name).await,
        }
    }
}

/// A device that wrote over what another did, and stopped there, with no time to look: the next
/// change, of whichever device, brings back what it wrote over.
#[tokio::test(flavor = "multi_thread")]
async fn what_a_stopped_device_wrote_over_comes_back() {
    let Some(lab) = lab_url() else { return };
    let proxy = Proxy::start(&lab);
    let ada = one(&lab, "stopped", Some(proxy.url()), None).await;
    ada.put("cup").await.unwrap();
    ada.put("kiln").await.unwrap();
    ada.settled(&["cup", "kiln"]).await;
    let (tablet, _handle, _list) = syncing(&ada.store, &lab, &ada.name, PASSWORD).await;
    let late = proxy
        .add(&json!({"action": "stall", "method": "PUT", "path": PACKS_WRITTEN, "times": 1}))
        .await;
    let (mine, stopped) = tokio::join!(ada.put("clay"), async {
        kept_waiting(&proxy, "the pack on its way", "PUT", PACKS_WRITTEN).await;
        Change::Put("wheel").on(&tablet).await.unwrap();
        Change::Remove("kiln").on(&tablet).await.unwrap();
        // From here on the server gives no answer but to the writing itself.
        let no = json!({"errcode": "M_FORBIDDEN", "error": "Not now"});
        let mut rules = Vec::new();
        for path in ["/state$", "/messages"] {
            let rule =
                json!({"action": "fail", "status": 403, "json": no, "method": "GET", "path": path});
            rules.push(proxy.add(&rule).await);
        }
        proxy.remove(late).await;
        rules
    });
    mine.unwrap();
    for rule in stopped {
        proxy.remove(rule).await;
    }
    Change::Put("oven").on(&tablet).await.unwrap();
    ada.settled(&["clay", "cup", "oven", "wheel"]).await;
    ada.shows("all of it", &["clay", "cup", "oven", "wheel"])
        .await;
}

/// A picture that another device puts at the last moment in the second of two rooms, which is
/// being left: it comes along, also where the server is gone right after that.
#[tokio::test(flavor = "multi_thread")]
async fn a_picture_put_in_a_room_that_is_being_left_comes_along() {
    let Some(lab) = lab_url() else { return };
    let proxy = Proxy::start(&lab);
    let ada = one(&lab, "late", Some(proxy.url()), None).await;
    ada.put("cup").await.unwrap();
    let own = ada.settled(&["cup"]).await;
    let leaves = "/leave$";
    let mut all = vec!["cup".to_owned()];
    // Nothing goes wrong; the room cannot be read any more; it is not written to the first one.
    for (n, broken) in [None, Some(("GET", "/state$")), Some(("PUT", PACKS_WRITTEN))]
        .into_iter()
        .enumerate()
    {
        let names = |what: &str| format!("{what}{n}");
        let other = ada
            .api
            .create(&json!({
                "preset": "private_chat", "name": "My emoji", "creation_content": {"type": ROOM_TYPE},
                "initial_state": [{"type": LASTING, "state_key": "emoji-and-stickers",
                                   "content": old_pack(&[&names("clay")])}],
            }))
            .await;
        all.push(names("clay"));
        for _ in 0..100 {
            if ada.shown().await.0.contains(&names("clay")) {
                break;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        let left = proxy
            .add(&json!({"action": "stall", "method": "POST", "path": leaves, "times": 1}))
            .await;
        let mine = names("wheel");
        let (put, rule) = tokio::join!(ada.put(&mine), async {
            kept_waiting(&proxy, "the room being left", "POST", leaves).await;
            let pack = old_pack(&[&names("clay"), &names("late")]);
            ada.api
                .write(&other, LASTING, "emoji-and-stickers", &pack)
                .await;
            let rule = match broken {
                Some((method, path)) => Some(
                    proxy
                        .add(
                            &json!({"action": "fail", "status": 403, "method": method, "path": path,
                                     "json": {"errcode": "M_FORBIDDEN", "error": "Not now"}}),
                        )
                        .await,
                ),
                None => None,
            };
            proxy.remove(left).await;
            rule
        });
        put.unwrap();
        if let Some(rule) = rule {
            proxy.remove(rule).await;
            ada.put(&names("oven")).await.unwrap();
            all.push(names("oven"));
        }
        all.extend([names("late"), mine]);
        all.sort();
        let wanted: Vec<&str> = all.iter().map(String::as_str).collect();
        assert_eq!(ada.settled(&wanted).await, own);
        ada.shows("the late one", &wanted).await;
    }
}

/// Rooms on the list for every room that this device does not know: of someone else's only
/// what kind of room it is is asked, and one that does not answer stands in nobody's way. One
/// for own emoji that cannot be read is not taken for an empty one.
#[tokio::test(flavor = "multi_thread")]
async fn a_room_that_does_not_answer_stands_in_nobodys_way() {
    let Some(lab) = lab_url() else { return };
    let proxy = Proxy::start(&lab);
    let ada = one(&lab, "foreign", Some(proxy.url()), None).await;
    ada.put("cup").await.unwrap();
    let own = ada.settled(&["cup"]).await;
    let ben = format!("ownbea{}", common::run());
    register(&lab, &ben, PASSWORD).await;
    let ben = api_login(&lab, &ben, PASSWORD).await;
    let theirs =
        common::api_create_public_room(&lab, &ben, "Theirs", &format!("t{}", common::run())).await;
    let mut on = ada.api.kept(EVERYWHERE).await;
    for foreign in [&*theirs, "!nowhere:example.org"] {
        on["rooms"][foreign] = json!({"": {}});
    }
    ada.api.keep(EVERYWHERE, &on).await;
    let broken = proxy
        .add(&json!({"action": "fail", "status": 502, "json": "Bad gateway", "path": "/rooms/(!|%21)nowhere"}))
        .await;
    ada.put("kiln").await.unwrap();
    assert_eq!(ada.shown().await.0, ["cup", "kiln"]);
    let whole = proxy
        .log(&json!({"method": "GET", "path": "/state$"}))
        .await;
    let of = |room: &str| {
        room.trim_start_matches('!')
            .split(':')
            .next()
            .unwrap()
            .to_owned()
    };
    assert!(
        whole
            .iter()
            .all(|passed| passed.path.contains(&of(&own)) || passed.path.contains(&of(&ada.room))),
        "{whole:?}"
    );
    // They stay on the list, which is not this change's.
    let on = ada.api.kept(EVERYWHERE).await;
    assert_eq!(on["rooms"].as_object().unwrap().len(), 3, "{on}");
    proxy.remove(broken).await;

    // Its own that cannot be read: nothing is changed, and that is said.
    let broken = proxy
        .add(
            &json!({"action": "fail", "status": 502, "json": "Bad gateway", "method": "GET",
                     "path": format!("/rooms/[^/]*{}[^/]*/state$", of(&own))}),
        )
        .await;
    assert!(ada.put("wheel").await.is_err());
    proxy.remove(broken).await;
    assert_eq!(ada.api.own_rooms().await, std::slice::from_ref(&own));
    ada.put("wheel").await.unwrap();
    assert_eq!(ada.shown().await.0, ["cup", "kiln", "wheel"]);
}

/// What came of asking for a room is said as it is: not that there is no place for so many.
#[tokio::test(flavor = "multi_thread")]
async fn a_server_that_is_down_is_no_full_pack() {
    let Some(lab) = lab_url() else { return };
    let proxy = Proxy::start(&lab);
    let ada = one(&lab, "down", Some(proxy.url()), None).await;
    let many: Vec<PackImage> = (0..700).map(|i| image(&format!("p{i:04}"))).collect();
    let put = async || {
        ada.app
            .put_in_own_pack(many.clone(), None, PackUse::Both)
            .await
    };
    for (what, status, errcode, full) in [
        ("down", 502, None, false),
        ("busy", 429, Some("M_LIMIT_EXCEEDED"), false),
        ("not allowed", 403, Some("M_FORBIDDEN"), true),
    ] {
        let json = errcode.map_or(
            json!("Bad gateway"),
            |code| json!({"errcode": code, "error": "Not now"}),
        );
        let rule = proxy
            .add(&json!({"action": "fail", "status": status, "json": json, "method": "POST", "path": "/createRoom"}))
            .await;
        let said = put().await;
        assert_eq!(
            matches!(said, Err(Error::OwnPackFull)),
            full,
            "{what}: {said:?}"
        );
        assert!(said.is_err(), "{what}");
        // A few are kept all the same, with the account.
        ada.put("cup").await.unwrap();
        ada.app.remove_from_own_pack("cup").await.unwrap();
        proxy.remove(rule).await;
    }
    put().await.unwrap();
    assert_eq!(ada.shown().await.0.len(), 700);
}

/// A room that the user left, one that was upgraded, and one that someone else came into.
#[tokio::test(flavor = "multi_thread")]
async fn a_room_that_is_gone_is_made_anew() {
    let Some(lab) = lab_url() else { return };
    let mut ada = one(&lab, "gone", None, None).await;
    ada.put("cup").await.unwrap();
    let first = ada.settled(&["cup"]).await;
    ada.api
        .send(Method::POST, &format!("rooms/{first}/leave"), &json!({}))
        .await;
    ada.shows("nothing of the room that was left", &[]).await;
    assert_eq!(ada.app.left_rooms().await.unwrap(), []);
    ada.put("kiln").await.unwrap();
    let second = ada.settled(&["kiln"]).await;
    assert_ne!(first, second);

    // Upgraded: what it holds is still shown, and moves with the next change.
    let upgraded = ada
        .api
        .send(
            Method::POST,
            &format!("rooms/{second}/upgrade"),
            &json!({"new_version": "11"}),
        )
        .await;
    // (Until the device knows the room that took its place, a change would make another, and
    // the one after that put the two together.)
    let replacement = RoomId::parse(upgraded["replacement_room"].as_str().unwrap()).unwrap();
    for _ in 0..100 {
        let known = ada.app.client().get_room(&replacement);
        if known.is_some_and(|room| room.create_content().is_some()) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    ada.shows("the pack of the room that was upgraded", &["kiln"])
        .await;
    ada.put("wheel").await.unwrap();
    let third = ada.settled(&["kiln", "wheel"]).await;
    assert_ne!(third, second);
    // (Synapse gives the maker of a room no right to change what it upgraded to version 11 from
    // one of version 12: that one is no place for the pack, and another is made.)
    eprintln!(
        "the upgrade's own room is the one: {}",
        third == upgraded["replacement_room"]
    );
    assert!(find(&ada.list.borrow(), &third).is_none());

    // With someone else in it, it is a room like any other, whose pack is one of everywhere.
    let ben = format!("ownben{}", common::run());
    let ben = register(&lab, &ben, PASSWORD).await;
    ada.api
        .send(
            Method::POST,
            &format!("rooms/{third}/invite"),
            &json!({"user_id": ben}),
        )
        .await;
    wait_for(&mut ada.list, "the room with company", |rooms| {
        find(rooms, &third).map(|_| ())
    })
    .await;
    let shown = ada.app.emoticon_packs(&ada.room).await.unwrap();
    assert_eq!(shown.len(), 1);
    assert_eq!(shown[0].room_id.as_deref(), Some(&*third));
    ada.app
        .put_in_own_pack(vec![image("clay")], None, PackUse::Both)
        .await
        .unwrap();
    let shown = ada.app.emoticon_packs(&ada.room).await.unwrap();
    assert_eq!(
        shown
            .iter()
            .map(|pack| (pack.room_id.is_none(), names(pack)))
            .collect::<Vec<_>>(),
        [(true, vec!["clay"]), (false, vec!["kiln", "wheel"])]
    );
}

/// As many as can be saved as a ZIP: they go in at once, stand in several packs, and are one.
#[tokio::test(flavor = "multi_thread")]
async fn the_own_pack_holds_a_thousand() {
    let Some(lab) = lab_url() else { return };
    let ada = one(&lab, "many", None, None).await;
    let picture = ada.app.upload_for_pack("cup", PICTURE.to_vec()).await;
    let url = picture.unwrap().url;
    let many: Vec<PackImage> = (0..1000)
        .map(|n| PackImage {
            url: url.clone(),
            size: Some(PICTURE.len() as u64),
            ..image(&format!("picture_number_{n:04}"))
        })
        .collect();
    let wanted: Vec<String> = many.iter().map(|image| image.name.clone()).collect();
    ada.app
        .put_in_own_pack(many, None, PackUse::Emoji)
        .await
        .unwrap();
    assert_eq!(ada.shown().await.0, wanted);
    let own = ada
        .settled(&wanted.iter().map(String::as_str).collect::<Vec<_>>())
        .await;
    assert!(packs(&ada.api.state(&own).await, LASTING).len() > 2);
    let more = ada.put("one_more").await;
    assert!(matches!(more, Err(Error::OwnPackFull)), "{more:?}");
    // In the place of one that is there, there is always room; and it is saved whole.
    ada.app
        .put_in_own_pack(
            vec![PackImage {
                url,
                ..image("picture_number_0500")
            }],
            None,
            PackUse::Sticker,
        )
        .await
        .unwrap();
    assert_eq!(ada.shown().await.1, ["picture_number_0500"]);
    let zip = ada.app.export_emoji_zip(None, "").await.unwrap();
    let listed = String::from_utf8_lossy(&zip)
        .matches("picture_number_")
        .count();
    assert!(listed >= 1000, "{listed}");
}

/// What a user puts into a pack by hand, a room's or their own: a photo goes up made smaller, and
/// the pack says of it what is there; one that moves goes up as it is, and is in the pack's ZIP;
/// what not every app can show does not go up, and is said by its file's name.
/// A GIF that moves, 64 by 48, of at least `length` bytes: as many frames of noise as that takes.
/// (All of it is picture: what stands behind the pixels does not go up.)
fn moving_gif(length: usize) -> Vec<u8> {
    let mut gif = Vec::new();
    let mut encoder = image::codecs::gif::GifEncoder::new(&mut gif);
    let mut noise = 1_u32;
    // A frame takes more than a byte for each of its dots, whose greys follow no pattern.
    for _ in 0..length.div_ceil(64 * 48) {
        let shown = image::RgbaImage::from_fn(64, 48, |_, _| {
            noise ^= noise << 13;
            noise ^= noise >> 17;
            noise ^= noise << 5;
            let grey = noise.to_le_bytes()[1];
            image::Rgba([grey, grey, grey, 255])
        });
        encoder.encode_frame(image::Frame::new(shown)).unwrap();
    }
    drop(encoder);
    assert!(gif.len() >= length, "{}", gif.len());
    gif
}

/// A photo with a camera's notes: that it is to be turned a quarter to the right if `turn` is 6,
/// and where it was taken, 52° 22' 12.3" north. And with a comment, and more after its end.
fn photo_with_its_place(turn: u8) -> Vec<u8> {
    let mut jpeg = std::io::Cursor::new(Vec::new());
    image::RgbImage::from_fn(80, 60, |x, _| {
        image::Rgb(if x < 40 { [250, 0, 0] } else { [0, 0, 250] })
    })
    .write_to(&mut jpeg, image::ImageFormat::Jpeg)
    .unwrap();
    let jpeg = jpeg.into_inner();
    let mut notes = b"Exif\0\0MM\0\x2A\0\0\0\x08\0\x02".to_vec();
    notes.extend(b"\x01\x12\0\x03\0\0\0\x01\0");
    notes.push(turn);
    notes.extend(b"\0\0\x88\x25\0\x04\0\0\0\x01\0\0\0\x26\0\0\0\0");
    // The place: north, and the three parts of how far, which stand after it.
    notes.extend(b"\0\x02\0\x01\0\x02\0\0\0\x02N\0\0\0");
    notes.extend(b"\0\x02\0\x05\0\0\0\x03\0\0\0\x44\0\0\0\0");
    notes.extend(PLACE);
    let part = |marker: u8, said: &[u8]| {
        let length = u16::try_from(said.len() + 2).unwrap().to_be_bytes();
        [&[0xFF, marker][..], &length, said].concat()
    };
    [
        &jpeg[..2],
        &part(0xE1, &notes),
        &part(0xFE, PLACE),
        &jpeg[2..],
        PLACE,
    ]
    .concat()
}

/// 52, 22 and 12.3, as a camera writes them.
const PLACE: &[u8] = b"\0\0\0\x34\0\0\0\x01\0\0\0\x16\0\0\0\x01\0\0\x04\xCE\0\0\0\x64";

/// Nothing in a pack is encrypted: where a photo was taken does not go up with it, whichever way
/// it is imported, nor into a ZIP of a pack that another app put it into.
#[tokio::test(flavor = "multi_thread")]
async fn where_a_photo_was_taken_does_not_go_up_with_an_import() {
    let Some(lab) = lab_url() else { return };
    let ada = one(&lab, "place", None, None).await;
    let (app, room) = (&ada.app, &*ada.room);
    let says = |bytes: &[u8]| {
        let has = |what: &[u8]| bytes.windows(what.len()).any(|part| part == what);
        has(PLACE) || has(b"Exif")
    };
    let photos = [
        ("lying.jpg", photo_with_its_place(1)),
        ("standing.jpg", photo_with_its_place(6)),
    ];
    assert!(photos.iter().all(|(_, photo)| says(photo)));

    // Another app's pack, with the photos as they are.
    let mut theirs = serde_json::Map::new();
    for (name, photo) in &photos {
        let sent = ada
            .api
            .http
            .post(format!("{lab}/_matrix/media/v3/upload"))
            .bearer_auth(&ada.api.token)
            .header("content-type", "image/jpeg")
            .body(photo.clone())
            .send();
        let sent: Value = sent.await.unwrap().json().await.unwrap();
        let source = json!({ "url": sent["content_uri"] }).to_string();
        let there = app.media(&source).await.unwrap();
        assert!(says(&there), "{name}: as they put it there");
        let name = name.trim_end_matches(".jpg");
        theirs.insert(name.to_owned(), json!({ "url": sent["content_uri"] }));
    }
    let pack = json!({ "pack": { "display_name": "Theirs" }, "images": theirs });
    let path = format!("rooms/{room}/state/{BEFORE}/theirs");
    ada.api.send(Method::PUT, &path, &pack).await;
    let mut zip = None;
    for _ in 0..50 {
        if let Ok(saved) = app.export_emoji_zip(Some(room), "theirs").await {
            zip = Some(saved);
            break;
        }
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
    let zip = zip.expect("their pack is saved");
    assert!(!says(&zip), "saved, of another app's pack");

    // The same photos in a ZIP that somebody else made: stored as they are.
    let zip = zip_of(&photos);
    assert!(says(&zip));
    let read = app.preview_emoji_zip(room, &zip).await.unwrap();
    assert_eq!((read.images.len(), read.skipped), (2, 0));
    let names: Vec<String> = read.images.into_iter().map(|image| image.name).collect();
    let taken = app.import_emoji_zip(room, "From a ZIP", &zip, &names).await;
    assert_eq!(taken.unwrap(), 2);
    let files = || {
        photos.iter().map(|(name, bytes)| smaltino_core::EmojiFile {
            name: (*name).to_owned(),
            bytes: bytes.clone(),
        })
    };
    let read = app.preview_emoji_files(room, files().collect()).await;
    let names: Vec<String> = read.unwrap().images.into_iter().map(|i| i.name).collect();
    let taken = app
        .import_emoji_files(room, "From files", files().collect(), &names)
        .await;
    assert_eq!(taken.unwrap(), 2);

    let mut seen = 0;
    for pack in packs(&ada.api.state(room).await, LASTING).values() {
        for (name, image) in pack["images"].as_object().unwrap() {
            let source = json!({ "url": image["url"] }).to_string();
            let there = app.media(&source).await.unwrap();
            assert!(!says(&there), "{name} of {}", pack["pack"]);
            let shown = image::load_from_memory(&there).unwrap();
            // (The one that is to be turned stands upright.)
            let size = if name.starts_with("standing") {
                (60, 80)
            } else {
                (80, 60)
            };
            assert_eq!((shown.width(), shown.height()), size, "{name}");
            let info = &image["info"];
            assert_eq!([&info["w"], &info["h"]], [size.0, size.1], "{name}");
            assert_eq!(info["size"], there.len(), "{name}");
            seen += 1;
        }
    }
    assert_eq!(seen, 4);
}

/// A ZIP with these files in it as they are, not packed.
fn zip_of(files: &[(&str, Vec<u8>)]) -> Vec<u8> {
    let (mut zip, mut list) = (Vec::new(), Vec::new());
    for (name, bytes) in files {
        let check = !bytes.iter().fold(u32::MAX, |check, byte| {
            (0..8).fold(check ^ u32::from(*byte), |check, _| {
                (check >> 1) ^ if check & 1 == 1 { 0xEDB8_8320 } else { 0 }
            })
        });
        let size = u32::try_from(bytes.len()).unwrap().to_le_bytes();
        let named = u16::try_from(name.len()).unwrap().to_le_bytes();
        let start = u32::try_from(zip.len()).unwrap().to_le_bytes();
        let said = [
            &[20, 0, 0, 0, 0, 0, 0, 0, 0x21, 0x5A][..],
            &check.to_le_bytes(),
            &size,
            &size,
            &named,
            &[0, 0],
        ]
        .concat();
        zip.extend([&b"PK\x03\x04"[..], &said, name.as_bytes(), bytes].concat());
        list.extend(
            [
                &b"PK\x01\x02\x14\0"[..],
                &said,
                &[0; 10],
                &start,
                name.as_bytes(),
            ]
            .concat(),
        );
    }
    let count = u16::try_from(files.len()).unwrap().to_le_bytes();
    let (from, length) = (zip.len(), list.len());
    let word = |n: usize| u32::try_from(n).unwrap().to_le_bytes();
    let end = [
        &b"PK\x05\x06\0\0\0\0"[..],
        &count,
        &count,
        &word(length),
        &word(from),
        &[0, 0],
    ];
    [zip, list, end.concat()].concat()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_photo_put_into_a_pack_is_made_smaller_and_a_drawing_refused() {
    let Some(lab) = lab_url() else { return };
    let ada = one(&lab, "photo", None, None).await;
    let mut photo = std::io::Cursor::new(Vec::new());
    image::RgbImage::from_fn(3000, 2000, |x, y| {
        image::Rgb([x * y, x * 7, x ^ y].map(|n| n.to_le_bytes()[0]))
    })
    .write_to(&mut photo, image::ImageFormat::Jpeg)
    .unwrap();
    let photo = photo.into_inner();
    assert!(photo.len() > 1024 * 1024, "{}", photo.len());
    // (Larger than an emoji of an import may be.)
    let moving = moving_gif(1_500_000);
    let drawing = b"<svg xmlns='http://www.w3.org/2000/svg'/>";

    let refused = |result: Result<String, Error>| match result {
        Err(e @ Error::PictureRefused(..)) => e.of_file(Some("plan.svg".to_owned())).to_string(),
        other => panic!("{other:?}"),
    };
    let (app, room) = (&ada.app, &*ada.room);
    let key = app
        .make_pack(
            room,
            smaltino_core::PackDetails {
                name: "Shelf".to_owned(),
                attribution: None,
                usage: PackUse::Both,
                picture: None,
            },
        )
        .await
        .unwrap();
    let both = PackUse::Both;
    app.add_to_pack(room, "", "shelf", photo.clone(), both)
        .await
        .unwrap();
    app.add_to_pack(room, "", "wheel", moving.clone(), both)
        .await
        .unwrap();
    let said = refused(
        app.add_to_pack(room, "", "plan", drawing.to_vec(), both)
            .await,
    );
    assert!(
        said.starts_with("plan.svg ") && said.contains("WebP"),
        "{said}"
    );
    app.fill_pack(room, &key, "shelf", photo.clone())
        .await
        .unwrap();
    refused(app.fill_pack(room, &key, "plan", drawing.to_vec()).await);
    let mut own = Vec::new();
    for (name, bytes) in [("shelf", &photo), ("wheel", &moving)] {
        own.push(app.upload_for_pack(name, bytes.clone()).await.unwrap());
    }
    let refusal = app.upload_for_pack("plan", drawing.to_vec()).await;
    refused(refusal.map(|image| image.url));
    app.put_in_own_pack(own, None, both).await.unwrap();

    let held = packs(&ada.api.state(room).await, LASTING);
    let of_own = packs(
        &ada.api.state(&ada.settled(&["shelf", "wheel"]).await).await,
        LASTING,
    );
    let own = of_own.values().next().unwrap();
    assert_eq!(held[""]["images"].as_object().unwrap().len(), 2);
    assert_eq!(held[&key]["images"].as_object().unwrap().len(), 1);
    for (pack, name) in [
        (&held[""], "shelf"),
        (&held[&key], "shelf"),
        (own, "shelf"),
        (&held[""], "wheel"),
        (own, "wheel"),
    ] {
        let image = &pack["images"][name];
        let there = app.media(&json!({"url": image["url"]}).to_string()).await;
        let there = there.unwrap_or_else(|e| panic!("{image}: {e}"));
        let info = &image["info"];
        assert_eq!(info["size"], there.len(), "{image}");
        if name == "wheel" {
            assert!(there == moving, "not a byte changed");
            assert_eq!(info["mimetype"], "image/gif");
            assert_eq!([&info["w"], &info["h"]], [64, 48]);
        } else {
            let small = image::load_from_memory(&there).unwrap();
            assert_eq!((small.width(), small.height()), (512, 341));
            assert_eq!(info["mimetype"], "image/jpeg");
            assert_eq!([&info["w"], &info["h"]], [512, 341]);
            assert!(there.len() < 200_000, "{}", there.len());
        }
    }
    // Both packs are saved whole, and what was saved can be imported.
    for (room_id, key) in [(Some(room), ""), (None, "")] {
        let zip = app.export_emoji_zip(room_id, key).await.unwrap();
        let read = app.preview_emoji_zip(room, &zip).await.unwrap();
        assert_eq!((read.images.len(), read.skipped), (2, 0));
        assert!(read.images.iter().any(|image| image.mime == "image/gif"));
    }
}
