//! The demo world of the store screenshots (scripts/store-shots/README.md), made on a LAB
//! homeserver: a handful of made-up people with pictures of their own, a group planning a
//! weekend in Lisbon (photos, a poll, a voice message, reactions, a reply), a book club with
//! a thread, conversations of two, a family group and a space of a neighbourhood with rooms
//! in it. Everything private is end-to-end encrypted, as it would be.
//!
//!     cargo run -p smaltino-core --example store_shots -- LAB_URL ASSETS WORLD_JSON [DEVICES]
//!
//! ASSETS is the folder of pictures `scripts/store-shots/render.mjs assets` made, and a voice
//! message (`voice.ogg`). It goes in two steps:
//!
//! 1. The people, their pictures and the rooms, with nobody having said anything yet. The
//!    account the screenshots are taken with (Maya) has a device here with recovery set up;
//!    `WORLD_JSON` then says how to sign in as her and her recovery key.
//! 2. Once `DEVICES` new devices of Maya's (default 1) are there and verified (the app under
//!    the camera, signed in and let in with the recovery key), everything is said. So the
//!    app reads it all as it comes, as a device that was there: from a backup, each message
//!    would carry the grey shield of a key whose origin cannot be proven. `WORLD_JSON` then
//!    has `"said": true`.
//!
//! Names on the server are made-up first names with a number (`maya42`), new each run, as a
//! lab server keeps every account it ever had.
#![recursion_limit = "256"]

#[path = "../tests/common/mod.rs"]
#[allow(dead_code, unused_imports, clippy::all, clippy::pedantic)]
mod common;

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use smaltino_core::{
    App, Attachment, EventBody, Mention, StoreConfig, TimelineHandle, TimelineItem,
};
use tokio::sync::watch;

/// The people of the world: the key their account is named after, the name they go by and
/// their picture (none for some, as with real people: the app shows their initial).
const PEOPLE: [(&str, &str, Option<&str>); 9] = [
    ("maya", "Maya", Some("avatar-maya.png")),
    ("leo", "Leo", Some("avatar-leo.png")),
    ("ines", "Inês", Some("avatar-ines.png")),
    ("sam", "Sam", Some("avatar-sam.png")),
    ("noor", "Noor", Some("avatar-noor.png")),
    ("priya", "Priya", Some("avatar-priya.png")),
    ("jonas", "Jonas", Some("avatar-jonas.png")),
    ("tomas", "Tomás", None),
    ("ana", "Ana", None),
];
const MAYA: usize = 0;
const LEO: usize = 1;
const INES: usize = 2;
const SAM: usize = 3;
const NOOR: usize = 4;
const PRIYA: usize = 5;
const JONAS: usize = 6;
const TOMAS: usize = 7;
const ANA: usize = 8;

/// How long step 2 waits for the apps' devices: a build for iOS comes first there.
const DEVICES_WITHIN: Duration = Duration::from_mins(90);

type Items = watch::Receiver<Vec<TimelineItem>>;

struct World {
    lab: String,
    assets: PathBuf,
    apps: Vec<App>,
    ids: Vec<String>,
    /// The timelines opened so far, by person and room.
    open: HashMap<(usize, String), (TimelineHandle, Items)>,
    // (The stores of the devices, kept until the end.)
    _stores: Vec<tempfile::TempDir>,
}

impl World {
    fn id(&self, who: usize) -> String {
        self.ids[who].clone()
    }

    fn asset(&self, name: &str) -> Vec<u8> {
        std::fs::read(self.assets.join(name)).unwrap_or_else(|e| panic!("{name}: {e}"))
    }

    async fn timeline(&mut self, who: usize, room: &str) -> &mut (TimelineHandle, Items) {
        if !self.open.contains_key(&(who, room.to_owned())) {
            let (on_items, items) = common::channel::<Vec<TimelineItem>>();
            let timeline = self.apps[who]
                .open_timeline(room, on_items)
                .await
                .unwrap_or_else(|e| panic!("{} opens {room}: {e}", PEOPLE[who].0));
            self.open.insert((who, room.to_owned()), (timeline, items));
        }
        self.open.get_mut(&(who, room.to_owned())).unwrap()
    }

    /// Waits until `who` sees an event in `room` that `wanted` picks, with its ID on the server;
    /// gives its item's ID and its event ID.
    async fn seen(
        &mut self,
        who: usize,
        room: &str,
        what: &str,
        wanted: impl Fn(&EventBody) -> bool,
    ) -> (String, String) {
        let (_, items) = self.timeline(who, room).await;
        common::wait_within(Duration::from_secs(120), items, what, |items| {
            items.iter().rev().find_map(|item| match item {
                TimelineItem::Event {
                    id,
                    event_id: Some(event_id),
                    body,
                    ..
                } if wanted(body) => Some((id.clone(), event_id.clone())),
                _ => None,
            })
        })
        .await
    }

    /// `who` says `text` in `room`, and it reaches the server.
    async fn say(&mut self, who: usize, room: &str, text: &str) -> String {
        self.say_naming(who, room, text, &[]).await
    }

    /// As `say`, the people of `naming` (by their place in PEOPLE) pointed at by their name.
    async fn say_naming(&mut self, who: usize, room: &str, text: &str, naming: &[usize]) -> String {
        let mentions: Vec<Mention> = naming
            .iter()
            .map(|n| Mention {
                user_id: self.id(*n),
                text: format!("@{}", PEOPLE[*n].1),
            })
            .collect();
        let (timeline, _) = self.timeline(who, room).await;
        timeline
            .send_message(text, &mentions)
            .await
            .unwrap_or_else(|e| panic!("{text}: {e}"));
        let letters = alphanumeric(text);
        self.seen(who, room, &format!("\"{text}\""), |body| {
            matches!(body, EventBody::Text { text: said, .. } if alphanumeric(said) == letters)
        })
        .await
        .1
    }

    /// `who` answers the event `to` (an event ID) in `room` with `text`.
    async fn answer(&mut self, who: usize, room: &str, to: &str, text: &str) {
        let id = self.item_of(who, room, to).await;
        let (timeline, _) = self.timeline(who, room).await;
        timeline.send_reply(&id, text, &[]).await.unwrap();
        self.seen(
            who,
            room,
            text,
            |body| matches!(body, EventBody::Text { text: said, .. } if said == text),
        )
        .await;
    }

    /// The item ID, in `who`'s timeline of `room`, of the event `event_id`.
    async fn item_of(&mut self, who: usize, room: &str, event_id: &str) -> String {
        let (_, items) = self.timeline(who, room).await;
        common::wait_within(Duration::from_secs(120), items, event_id, |items| {
            items.iter().find_map(|item| match item {
                TimelineItem::Event {
                    id,
                    event_id: Some(e),
                    ..
                } if e == event_id => Some(id.clone()),
                _ => None,
            })
        })
        .await
    }

    /// `who` sends the picture `asset` with `caption`.
    async fn picture(&mut self, who: usize, room: &str, asset: &str, caption: &str) -> String {
        let bytes = self.asset(asset);
        let (width, height) = if asset.ends_with("mosaic.jpg") {
            (960, 640)
        } else {
            (1600, 1200)
        };
        let filename = asset.trim_start_matches("photo-").to_owned();
        let (timeline, _) = self.timeline(who, room).await;
        timeline
            .send_file(Attachment {
                filename: filename.clone(),
                mime: "image/jpeg".to_owned(),
                bytes,
                width: Some(width),
                height: Some(height),
                duration: None,
                caption: Some(caption.to_owned()),
                thumbnail: None,
                voice: None,
            })
            .await
            .unwrap();
        self.seen(
            who,
            room,
            &filename,
            |body| matches!(body, EventBody::Media { filename: f, .. } if *f == filename),
        )
        .await
        .1
    }

    /// `who` sends a voice message of `seconds`.
    async fn voice(&mut self, who: usize, room: &str, seconds: u64) {
        let bytes = self.asset("voice.ogg");
        // Loudness over time, as speech has it: words and the pauses between them.
        let shape: Vec<f32> = (0..100_u8)
            .map(|n| {
                let i = f32::from(n);
                let word = ((i * 0.55).sin() * 0.5 + 0.5) * ((i * 0.13 + 1.0).sin() * 0.35 + 0.65);
                let pause = if n % 23 > 19 { 0.15 } else { 1.0 };
                (0.12 + 0.85 * word * pause).min(1.0)
            })
            .collect();
        let (timeline, _) = self.timeline(who, room).await;
        timeline
            .send_file(Attachment {
                filename: "voice-message.ogg".to_owned(),
                mime: "audio/ogg".to_owned(),
                bytes,
                width: None,
                height: None,
                duration: Some(seconds * 1000),
                caption: None,
                thumbnail: None,
                voice: Some(shape),
            })
            .await
            .unwrap();
        self.seen(who, room, "the voice message", |body| {
            matches!(body, EventBody::Media { voice: true, .. })
        })
        .await;
    }

    /// `who` reacts with `key` to the event `event_id`.
    async fn react(&mut self, who: usize, room: &str, event_id: &str, key: &str) {
        let id = self.item_of(who, room, event_id).await;
        let (timeline, _) = self.timeline(who, room).await;
        timeline.toggle_reaction(&id, key).await.unwrap();
    }

    /// `who` answers in the thread under the event `under` with `text`.
    async fn in_thread(&mut self, who: usize, room: &str, under: &str, text: &str) {
        let (on_items, mut in_it) = common::channel::<Vec<TimelineItem>>();
        let thread = self.apps[who]
            .open_thread(room, under, on_items)
            .await
            .unwrap();
        thread.send_text(text).await.unwrap();
        common::wait_within(Duration::from_secs(120), &mut in_it, text, |items| {
            common::is_sent(items, text)
        })
        .await;
    }

    /// `who` chooses the answer that starts with `choice` in the poll `poll`.
    async fn vote(&mut self, who: usize, room: &str, poll: &str, choice: &str) {
        let id = self.item_of(who, room, poll).await;
        let (_, items) = self.timeline(who, room).await;
        let answer = common::wait_within(
            Duration::from_secs(120),
            items,
            "the poll's answers",
            |items| {
                items.iter().find_map(|item| match item {
                    TimelineItem::Event {
                        body: EventBody::Poll { answers, .. },
                        event_id: Some(e),
                        ..
                    } if e == poll => answers
                        .iter()
                        .find(|a| a.text.starts_with(choice))
                        .map(|a| a.id.clone()),
                    _ => None,
                })
            },
        )
        .await;
        let (timeline, _) = self.timeline(who, room).await;
        timeline.vote(&id, vec![answer]).await.unwrap();
    }

    /// `who` has read all of `room`.
    async fn read(&mut self, who: usize, room: &str) {
        // (After what is newest in it has come.)
        tokio::time::sleep(Duration::from_millis(300)).await;
        let (timeline, _) = self.timeline(who, room).await;
        timeline.mark_as_read().await.unwrap();
    }

    /// A room made by `by`, with the others invited and joined.
    async fn room(
        &mut self,
        by: usize,
        name: &str,
        others: &[usize],
        picture: Option<&str>,
    ) -> String {
        let invite: Vec<String> = others.iter().map(|o| self.id(*o)).collect();
        let room = self.apps[by]
            .create_room(Some(name), &invite, true, None)
            .await
            .unwrap_or_else(|e| panic!("{name}: {e}"));
        if let Some(picture) = picture {
            self.apps[by]
                .set_room_picture(&room, "image/png", self.asset(picture))
                .await
                .unwrap();
        }
        for other in others {
            self.apps[*other].join_room(&room).await.unwrap();
        }
        eprintln!("room {name}: {room}");
        room
    }

    /// A conversation of two that `by` starts with `with`.
    async fn conversation(&mut self, by: usize, with: usize) -> String {
        let room = self.apps[by]
            .start_direct_chat(&self.id(with))
            .await
            .unwrap();
        self.apps[with].join_room(&room).await.unwrap();
        eprintln!(
            "conversation {} and {}: {room}",
            PEOPLE[by].1, PEOPLE[with].1
        );
        room
    }
}

/// What a message says in letters and digits alone: as sent, and as shown with its mentions.
fn alphanumeric(text: &str) -> String {
    text.chars().filter(|c| c.is_alphanumeric()).collect()
}

/// Free account names for everyone, with one number: tried until all are free.
async fn free_names(lab: &str) -> String {
    let http = reqwest::Client::new();
    let mut seed = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .subsec_nanos();
    'tries: for _ in 0..50 {
        seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
        let number = format!("{}", 10 + (seed >> 8) % 990);
        for (key, ..) in PEOPLE {
            let answer = http
                .get(format!(
                    "{lab}/_matrix/client/v3/register/available?username={key}{number}"
                ))
                .send()
                .await
                .expect("lab server reachable");
            if !answer.status().is_success() {
                continue 'tries;
            }
        }
        return number;
    }
    panic!("no free names on the lab server");
}

/// The devices of `user` that the user's identity vouches for (signed by the self-signing
/// key), as the server lists them; the device asking is left out.
async fn verified_devices(lab: &str, app: &App) -> Vec<String> {
    let token = common::token(app);
    let user = app.user_id().to_owned();
    let answer: serde_json::Value = reqwest::Client::new()
        .post(format!("{lab}/_matrix/client/v3/keys/query"))
        .bearer_auth(&token)
        .json(&serde_json::json!({ "device_keys": { &user: [] } }))
        .send()
        .await
        .expect("lab server reachable")
        .json()
        .await
        .expect("a JSON response");
    let ssk = answer["self_signing_keys"][&user]["keys"]
        .as_object()
        .and_then(|keys| keys.keys().next().cloned());
    let Some(ssk) = ssk else { return Vec::new() };
    answer["device_keys"][&user]
        .as_object()
        .map_or_default(|devices| {
            devices
                .iter()
                .filter(|(id, keys)| {
                    id.as_str() != app.device_id() && keys["signatures"][&user].get(&ssk).is_some()
                })
                .map(|(id, _)| id.clone())
                .collect()
        })
}

fn write_world(path: &Path, world: &serde_json::Value) {
    let text = serde_json::to_string_pretty(world).unwrap();
    let fresh = path.with_extension("json.new");
    std::fs::write(&fresh, text).unwrap();
    std::fs::rename(&fresh, path).unwrap();
}

#[tokio::main]
#[allow(clippy::too_many_lines)] // the whole world, told in order
async fn main() {
    common::init_logging();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (lab, assets, out, devices) = match args.as_slice() {
        [lab, assets, out] => (lab.clone(), assets.clone(), out.clone(), 1),
        [lab, assets, out, n] => (
            lab.clone(),
            assets.clone(),
            out.clone(),
            n.parse().expect("DEVICES: a number"),
        ),
        _ => {
            eprintln!("usage: store_shots LAB_URL ASSETS WORLD_JSON [DEVICES]");
            std::process::exit(2);
        }
    };
    let out = PathBuf::from(out);
    let started = Instant::now();

    // The people, signed in as a device each, named and pictured.
    let number = free_names(&lab).await;
    let mut apps = Vec::new();
    let mut ids = Vec::new();
    let mut stores = Vec::new();
    for (key, name, _) in PEOPLE {
        let account = format!("{key}{number}");
        let password = format!("{account}-demo-password");
        ids.push(
            common::register(&lab, &account, &password)
                .await
                .to_string(),
        );
        let store = tempfile::tempdir().unwrap();
        let config = StoreConfig {
            base: store.path().to_string_lossy().into_owned(),
            key: None,
        };
        let app = App::login(&config, &lab, &account, &password, "Smaltino")
            .await
            .unwrap_or_else(|e| panic!("{account} signs in: {e}"));
        app.start_sync().await;
        app.set_display_name(name).await.unwrap();
        // Agreed to the community rules, so that the apps signed in as them go to the rooms.
        app.agree_to_rules().await.unwrap();
        apps.push(app);
        stores.push(store);
    }
    let mut world = World {
        lab: lab.clone(),
        assets: PathBuf::from(assets),
        apps,
        ids,
        open: HashMap::new(),
        _stores: stores,
    };
    for (n, (_, _, picture)) in PEOPLE.iter().enumerate() {
        if let Some(picture) = picture {
            let bytes = world.asset(picture);
            world.apps[n].set_avatar("image/png", bytes).await.unwrap();
        }
        common::wait_until_reachable(&world.lab, &world.apps[n]).await;
    }
    let recovery_key = world.apps[MAYA].new_recovery_key().await.unwrap();
    eprintln!("people made in {} s", started.elapsed().as_secs());

    // The rooms, nothing said in them yet.
    let lisbon = world
        .room(
            LEO,
            "Weekend in Lisbon",
            &[MAYA, INES, SAM, NOOR],
            Some("room-lisbon.png"),
        )
        .await;
    let with_leo = world.conversation(LEO, MAYA).await;
    let books = world
        .room(
            PRIYA,
            "Book club",
            &[MAYA, JONAS, INES, NOOR],
            Some("room-bookclub.png"),
        )
        .await;
    let family = world
        .room(ANA, "Family", &[MAYA, TOMAS], Some("room-family.png"))
        .await;
    let with_noor = world.conversation(NOOR, MAYA).await;
    let climbing = world
        .room(SAM, "Climbing Tuesdays", &[MAYA, JONAS, TOMAS], None)
        .await;
    // A neighbourhood's space, with its rooms open to anyone (and so not encrypted).
    let neighbours = [MAYA, PRIYA, SAM, TOMAS];
    let invite: Vec<String> = neighbours.iter().map(|n| world.id(*n)).collect();
    let space = world.apps[JONAS]
        .create_space("Riverside Commons", &invite)
        .await
        .unwrap();
    world.apps[JONAS]
        .set_room_picture(&space, "image/png", world.asset("space-riverside.png"))
        .await
        .unwrap();
    for n in neighbours {
        world.apps[n].join_room(&space).await.unwrap();
    }
    let mut in_space = Vec::new();
    for (name, picture) in [
        ("Community garden", Some("room-garden.png")),
        ("Tool library", None),
        ("Saturday market", None),
    ] {
        let room = world.apps[JONAS]
            .create_room_with(Some(name), &[], false, Some(&space), true, None)
            .await
            .unwrap();
        if let Some(picture) = picture {
            world.apps[JONAS]
                .set_room_picture(&room, "image/png", world.asset(picture))
                .await
                .unwrap();
        }
        for n in neighbours {
            world.apps[n].join_room(&room).await.unwrap();
        }
        eprintln!("room {name} (in the space): {room}");
        in_space.push(room);
    }
    let (garden, tools, market) = (
        in_space[0].clone(),
        in_space[1].clone(),
        in_space[2].clone(),
    );

    let maya_account = format!("maya{number}");
    let mut about = serde_json::json!({
        "lab": lab,
        "username": maya_account,
        "password": format!("{maya_account}-demo-password"),
        "user_id": world.id(MAYA),
        "recovery_key": recovery_key,
        "seed_device": world.apps[MAYA].device_id(),
        "devices": devices,
        "rooms": {
            "lisbon": lisbon, "leo": with_leo, "books": books, "family": family, "noor": with_noor,
            "climbing": climbing, "space": space, "garden": garden, "tools": tools, "market": market,
        },
        "said": false,
    });
    write_world(&out, &about);
    eprintln!(
        "world made in {} s: {}; waiting for {devices} verified device(s) of {}",
        started.elapsed().as_secs(),
        out.display(),
        world.id(MAYA)
    );

    // Step 2, once the apps' devices are there and verified.
    let waited = Instant::now();
    loop {
        let found = verified_devices(&lab, &world.apps[MAYA]).await;
        if found.len() >= devices {
            eprintln!("verified devices: {found:?}");
            break;
        }
        assert!(
            waited.elapsed() < DEVICES_WITHIN,
            "no {devices} verified device(s) of Maya's came"
        );
        tokio::time::sleep(Duration::from_secs(2)).await;
    }
    // (So that everyone's next look at Maya's devices finds them.)
    tokio::time::sleep(Duration::from_secs(3)).await;
    let saying = Instant::now();

    // Said from the bottom of the room list up: the room said last comes first in it.
    world
        .say(
            TOMAS,
            &tools,
            "Has anyone seen the long ladder? It's not on its hook.",
        )
        .await;
    world
        .say(
            JONAS,
            &tools,
            "Priya borrowed it for her gutters, back on Friday 👍",
        )
        .await;
    world
        .say(MAYA, &tools, "Could I book the drill for Sunday morning?")
        .await;
    world
        .say(JONAS, &tools, "It's yours. The bits are in the blue case.")
        .await;
    world.read(MAYA, &tools).await;

    world
        .say(
            PRIYA,
            &market,
            "The stall list for Saturday is up on the board.",
        )
        .await;
    world
        .say(SAM, &market, "We're bringing the lemonade stand again 🍋")
        .await;
    world
        .say(JONAS, &market, "Setup starts at 8. Coffee is on me ☕")
        .await;
    world.read(MAYA, &market).await;

    world
        .say(SAM, &climbing, "Tuesday, 7 pm at the wall?")
        .await;
    world
        .say(JONAS, &climbing, "In. I'm bringing the new rope.")
        .await;
    world
        .say(
            TOMAS,
            &climbing,
            "Count me in, my fingers have finally healed 😅",
        )
        .await;
    world.say(MAYA, &climbing, "See you there! 🧗").await;

    world
        .say(
            NOOR,
            &with_noor,
            "Thank you for the plant cutting! It already has a new leaf 🌱",
        )
        .await;
    world
        .say(
            MAYA,
            &with_noor,
            "Yay! I told you it would love your window.",
        )
        .await;
    world
        .say(
            NOOR,
            &with_noor,
            "I'm baking you a lemon cake as a thank-you 🍋",
        )
        .await;
    world
        .say(
            MAYA,
            &with_noor,
            "You really don't have to… but I won't say no 😄",
        )
        .await;

    world
        .say(
            ANA,
            &family,
            "Sunday lunch at ours? Dad is making his famous paella 🥘",
        )
        .await;
    world.say(TOMAS, &family, "I'll bring dessert!").await;
    world
        .say(
            MAYA,
            &family,
            "Wouldn't miss it ❤️ I'll bring flowers for Mum.",
        )
        .await;

    let tomatoes = world
        .picture(
            JONAS,
            &garden,
            "photo-tomatoes.jpg",
            "First tomatoes of the season! 🍅",
        )
        .await;
    world
        .say(
            PRIYA,
            &garden,
            "They look amazing! The yellow one is mine 😄",
        )
        .await;
    world.react(SAM, &garden, &tomatoes, "😍").await;
    world.react(PRIYA, &garden, &tomatoes, "😍").await;
    world
        .say(SAM, &garden, "The watering rota for next week is pinned.")
        .await;
    world
        .say(
            TOMAS,
            &garden,
            "Who's free to help build the new compost bin on Saturday?",
        )
        .await;
    world
        .say(JONAS, &garden, "Me! I'll bring the wood 🪵")
        .await;

    world
        .say(
            PRIYA,
            &books,
            "Next month's pick: The Glass Archipelago 📚 Who's in?",
        )
        .await;
    world
        .say(JONAS, &books, "Already on chapter 3. It's gorgeous.")
        .await;
    world
        .say(NOOR, &books, "Picking up my copy at the library today")
        .await;
    world.say(MAYA, &books, "In! I loved her first book.").await;
    let chapter = world
        .say(
            PRIYA,
            &books,
            "Chapter 7 — I did NOT see that ending coming 😭",
        )
        .await;
    world
        .in_thread(
            INES,
            &books,
            &chapter,
            "The lighthouse scene! I had to put the book down for a minute.",
        )
        .await;
    world
        .in_thread(
            JONAS,
            &books,
            &chapter,
            "Same. And that letter in the last line…",
        )
        .await;
    world
        .in_thread(
            MAYA,
            &books,
            &chapter,
            "I read it twice. Best chapter so far.",
        )
        .await;
    world
        .in_thread(
            NOOR,
            &books,
            &chapter,
            "No spoilers please, I'm only on chapter 5! 🙈",
        )
        .await;
    world.react(JONAS, &books, &chapter, "😭").await;
    world.react(INES, &books, &chapter, "😭").await;
    world.react(MAYA, &books, &chapter, "😭").await;
    world.react(NOOR, &books, &chapter, "🙈").await;
    let meeting = world
        .say(
            INES,
            &books,
            "Meeting at my place on the 18th? I'll make tea 🫖",
        )
        .await;
    world.react(PRIYA, &books, &meeting, "👍").await;
    world.react(JONAS, &books, &meeting, "👍").await;
    world
        .say_naming(
            INES,
            &books,
            "@Maya, could you bring your famous biscuits? 🍪",
            &[MAYA],
        )
        .await;
    world.say(NOOR, &books, "Perfect, see you all there!").await;

    world
        .say(
            LEO,
            &with_leo,
            "Got the keys from our host 🔑 The flat has a balcony!",
        )
        .await;
    world
        .say(
            MAYA,
            &with_leo,
            "No way! Morning coffee with a view then ☕",
        )
        .await;
    world
        .say(
            LEO,
            &with_leo,
            "That's the plan. Your flight lands at 9:40, right?",
        )
        .await;
    world
        .say(MAYA, &with_leo, "Yes! I'll text you from the airport.")
        .await;
    world
        .say(
            LEO,
            &with_leo,
            "Can't wait. I'll be the one holding a sign 😄",
        )
        .await;

    world
        .say(LEO, &lisbon, "Flights are booked, everyone ✈️")
        .await;
    world
        .say(
            NOOR,
            &lisbon,
            "Finally!! I've been dreaming about this trip all year",
        )
        .await;
    world
        .say(SAM, &lisbon, "Who's in charge of the playlist? 🎶")
        .await;
    world
        .say(
            INES,
            &lisbon,
            "Me. And I made a list of places to eat. Pastries first, obviously 🥐",
        )
        .await;
    let mosaic = world
        .picture(
            NOOR,
            &lisbon,
            "photo-mosaic.jpg",
            "We have to see the old mosaics this time 😍",
        )
        .await;
    world
        .answer(MAYA, &lisbon, &mosaic, "Adding it to the list!")
        .await;
    let sunset = world
        .picture(
            LEO,
            &lisbon,
            "photo-sunset.jpg",
            "The view from the balcony, says our host 🌅",
        )
        .await;
    world.react(MAYA, &lisbon, &sunset, "😍").await;
    world.react(INES, &lisbon, &sunset, "😍").await;
    world.react(NOOR, &lisbon, &sunset, "😍").await;
    world.react(SAM, &lisbon, &sunset, "🔥").await;
    let answers = [
        "Seafood by the river".to_owned(),
        "A small tasca in the old town".to_owned(),
        "A rooftop with a view".to_owned(),
    ];
    {
        let (timeline, _) = world.timeline(SAM, &lisbon).await;
        timeline
            .send_poll("Dinner on Saturday?", &answers, false, false)
            .await
            .unwrap();
    }
    let (_, poll) = world
        .seen(SAM, &lisbon, "the poll", |body| {
            matches!(body, EventBody::Poll { .. })
        })
        .await;
    world.vote(LEO, &lisbon, &poll, "A rooftop").await;
    world.vote(INES, &lisbon, &poll, "A small tasca").await;
    world.vote(NOOR, &lisbon, &poll, "A rooftop").await;
    world.vote(SAM, &lisbon, &poll, "Seafood").await;
    world.vote(MAYA, &lisbon, &poll, "A rooftop").await;
    world
        .say(MAYA, &lisbon, "Voted! Rooftop, for the sunset ✨")
        .await;
    let street = world
        .picture(
            INES,
            &lisbon,
            "photo-tiles.jpg",
            "Our street, by the way 💙",
        )
        .await;
    world.react(LEO, &lisbon, &street, "💙").await;
    world.react(SAM, &lisbon, &street, "💙").await;
    world.voice(NOOR, &lisbon, 14).await;

    // Everyone else has read what was said where they are: their marks under the newest.
    for (who, room) in [
        (LEO, &lisbon),
        (INES, &lisbon),
        (SAM, &lisbon),
        (PRIYA, &books),
        (JONAS, &books),
        (INES, &books),
        (ANA, &family),
        (TOMAS, &family),
        (NOOR, &with_noor),
        (SAM, &climbing),
        (JONAS, &climbing),
    ] {
        world.read(who, room).await;
    }
    eprintln!("everything said in {} s", saying.elapsed().as_secs());
    about["said"] = serde_json::Value::Bool(true);
    write_world(&out, &about);
    // A moment for the receipts to reach everyone before the devices go.
    tokio::time::sleep(Duration::from_secs(5)).await;
}
