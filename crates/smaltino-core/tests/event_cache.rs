//! The SDK's event cache (`vendor/matrix-sdk/src/event_cache/`), fed by a stand-in homeserver:
//! what it keeps of a room, and of a thread, when the sync's answers come. It takes the
//! answers of sliding sync and of `/sync` the same way, so the stand-in answers `/sync`,
//! one answer after the other. These tests need no lab server.

use std::time::Duration;

use matrix_sdk::{
    Client, SessionMeta, SessionTokens, ThreadingSupport,
    authentication::matrix::MatrixSession,
    config::SyncSettings,
    deserialized_responses::TimelineEvent,
    event_cache::{RoomEventCache, RoomEventCacheUpdate, Subscriber, ThreadEventCache},
    ruma::{
        OwnedRoomId, events::room::message::RoomMessageEventContent, owned_event_id, owned_room_id,
        owned_user_id,
    },
};
use matrix_sdk_ui::eyeball_im::VectorDiff;
use serde_json::{Value, json};
use wiremock::{
    Mock, MockServer, Request, ResponseTemplate,
    matchers::{method, path, path_regex, query_param},
};

const ME: &str = "@me:example.org";
const FRIEND: &str = "@friend:example.org";

fn room() -> OwnedRoomId {
    owned_room_id!("!talk:example.org")
}

/// A homeserver that answers `/sync` with `answers` in turn, the first to a request
/// without `since`, each next one to the `since` that the one before gave (`s1`, `s2`,
/// ...), and takes what the send queue sends: the event IDs it gives are `$mine1`,
/// `$mine2`, ...
async fn server(answers: Vec<Value>) -> MockServer {
    if std::env::var_os("RUST_LOG").is_some() {
        let _ = tracing_subscriber::fmt()
            .with_env_filter(tracing_subscriber::EnvFilter::from_default_env())
            .with_test_writer()
            .try_init();
    }
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/_matrix/client/versions"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "versions": ["v1.11"] })))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/_matrix/client/v3/sync"))
        .respond_with(move |request: &Request| {
            let since = request
                .url
                .query_pairs()
                .find(|(name, _)| name == "since")
                .map(|(_, since)| since.into_owned());
            let n = since.map_or(0, |since| since[1..].parse::<usize>().unwrap());
            let mut answer = answers[n].clone();
            answer["next_batch"] = json!(format!("s{}", n + 1));
            ResponseTemplate::new(200).set_body_json(answer)
        })
        .mount(&server)
        .await;
    let sent = std::sync::atomic::AtomicUsize::new(0);
    Mock::given(method("PUT"))
        .and(path_regex(
            r"^/_matrix/client/v3/rooms/[^/]+/send/m\.room\.message/[^/]+$",
        ))
        .respond_with(move |_: &Request| {
            let n = sent.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1;
            ResponseTemplate::new(200).set_body_json(json!({ "event_id": format!("$mine{n}") }))
        })
        .mount(&server)
        .await;
    // The room is not encrypted.
    Mock::given(method("GET"))
        .and(path_regex(
            r"^/_matrix/client/v3/rooms/[^/]+/state/m\.room\.encryption/?$",
        ))
        .respond_with(ResponseTemplate::new(404).set_body_json(json!({
            "errcode": "M_NOT_FOUND", "error": "Event not found",
        })))
        .mount(&server)
        .await;
    server
}

/// A signed-in client of `server`, with threads kept apart as the app has them.
async fn client(server: &MockServer) -> Client {
    let client = Client::builder()
        .homeserver_url(server.uri())
        .with_threading_support(ThreadingSupport::Enabled {
            with_subscriptions: false,
        })
        .build()
        .await
        .unwrap();
    client
        .restore_session(MatrixSession {
            meta: SessionMeta {
                user_id: owned_user_id!("@me:example.org"),
                device_id: "SMALTINO".into(),
            },
            tokens: SessionTokens {
                access_token: "token".to_owned(),
                refresh_token: None,
            },
        })
        .await
        .unwrap();
    client
}

fn event(sender: &str, id: &str, content: Value) -> Value {
    let mut event = json!({
        "type": "m.room.message",
        "sender": sender,
        "event_id": id,
        "origin_server_ts": 1_700_000_000_000_u64,
    });
    event["content"] = content;
    event
}

/// The friend's message `$m{n}`.
fn message(n: usize) -> Value {
    event(
        FRIEND,
        &format!("$m{n}"),
        json!({ "msgtype": "m.text", "body": format!("message {n}") }),
    )
}

/// The friend's messages `$m{n}` for each `n` of `range`.
fn messages(range: std::ops::RangeInclusive<usize>) -> Vec<Value> {
    range.map(message).collect()
}

/// The friend's answer `$r{n}` in the thread under `$m1`.
fn answer_in_thread(n: usize) -> Value {
    event(
        FRIEND,
        &format!("$r{n}"),
        json!({
            "msgtype": "m.text",
            "body": format!("answer {n}"),
            "m.relates_to": {
                "rel_type": "m.thread",
                "event_id": "$m1",
                "is_falling_back": true,
                "m.in_reply_to": { "event_id": "$m1" },
            },
        }),
    )
}

/// An answer of the sync with `events` in the room's timeline.
fn answer(limited: bool, prev_batch: Option<&str>, events: Vec<Value>) -> Value {
    let mut answer = json!({
        "rooms": { "join": { room(): {
            "state": { "events": [
                { "type": "m.room.create", "state_key": "", "sender": FRIEND, "event_id": "$create",
                  "origin_server_ts": 1_700_000_000_000_u64, "content": { "room_version": "11" } },
                { "type": "m.room.member", "state_key": ME, "sender": ME, "event_id": "$me",
                  "origin_server_ts": 1_700_000_000_000_u64, "content": { "membership": "join" } },
                { "type": "m.room.member", "state_key": FRIEND, "sender": FRIEND, "event_id": "$friend",
                  "origin_server_ts": 1_700_000_000_000_u64, "content": { "membership": "join" } },
            ] },
            "timeline": { "limited": limited, "prev_batch": prev_batch },
        } } },
    });
    answer["rooms"]["join"][room().as_str()]["timeline"]["events"] = Value::Array(events);
    answer
}

/// The first answer: the room with the friend's messages 1 to 30, all there is.
fn first_answer() -> Value {
    answer(false, None, messages(1..=30))
}

/// The IDs of `events`, in order.
fn ids<'a>(events: impl IntoIterator<Item = &'a TimelineEvent>) -> Vec<String> {
    events
        .into_iter()
        .map(|event| {
            event
                .event_id()
                .map_or_else(String::new, ToString::to_string)
        })
        .collect()
}

/// `$m{n}` for each `n` of `range`, as `ids` gives them.
fn m(range: std::ops::RangeInclusive<usize>) -> Vec<String> {
    range.map(|n| format!("$m{n}")).collect()
}

/// What the room's cache holds in memory.
async fn held(cache: &RoomEventCache) -> Vec<String> {
    ids(&cache.events().await.unwrap())
}

/// What the thread's cache holds in memory.
async fn held_in_thread(cache: &ThreadEventCache) -> Vec<String> {
    ids(&cache.subscribe().await.unwrap().0)
}

/// How many gaps the room's cache holds in memory.
async fn gaps(cache: &RoomEventCache) -> usize {
    cache
        .debug_string()
        .await
        .iter()
        .filter(|chunk| chunk.contains("gap"))
        .count()
}

/// The sync's next answer, taken in.
async fn sync(client: &Client) {
    client
        .sync_once(SyncSettings::default().timeout(Duration::ZERO))
        .await
        .unwrap();
}

/// The first answer of a new sync session (one that expired, or an app that comes back)
/// has the room's latest events, limited to as many as the room asks for, with a token to
/// page back from: here the friend's messages 12 to 30, which the device holds, and 31,
/// which is new. The SDK's event cache took that for a gap before what came and let go of
/// all it held in memory but what came, which was the conversation on screen: it showed
/// messages 12 to 31 until it was paged back through again. It goes on from what the
/// cache holds, and is taken as an answer that is not limited: nothing is let go of, and
/// no gap goes before it. An answer after a hole (message 50 alone, after a burst) is still
/// what it was: the cache of a room that is not open lets go of what came before it, and it
/// pages back from there. (One that is open keeps it, and has the hole filled:
/// `a_burst_into_the_open_room_keeps_what_it_holds`.)
#[tokio::test(flavor = "multi_thread")]
async fn a_limited_answer_that_goes_on_from_what_the_device_holds_lets_go_of_nothing() {
    let after_the_expiry = {
        let mut events = messages(12..=30);
        events.push(message(31));
        answer(true, Some("p1"), events)
    };
    let after_a_hole = answer(true, Some("p2"), vec![message(50)]);
    let server = server(vec![first_answer(), after_the_expiry, after_a_hole]).await;
    let client = client(&server).await;
    sync(&client).await;
    let (cache, _handles) = client.event_cache().unwrap().room(&room()).await.unwrap();
    // The conversation is open.
    let (_events, open) = cache.subscribe().await.unwrap();
    assert_eq!(held(&cache).await, m(1..=30));

    sync(&client).await;
    assert_eq!(
        held(&cache).await,
        m(1..=31),
        "after the answer that goes on"
    );
    assert_eq!(
        gaps(&cache).await,
        0,
        "a gap before the answer that goes on"
    );

    // The conversation is closed.
    drop(open);
    sync(&client).await;
    assert_eq!(
        held(&cache).await,
        ["$m50"],
        "after the answer after a hole"
    );
}

/// The same for a thread that is open: its answers come with the room's answer, limited as
/// that is, and the thread's cache let go of all it held but what came, here the newest
/// answer in the thread alone (the two before it are older than the room's answer goes
/// back). What has no hole before it in the room has none in the thread. After a hole the
/// thread too lets go of what came before.
#[tokio::test(flavor = "multi_thread")]
async fn an_open_thread_keeps_what_it_holds_through_an_answer_that_goes_on() {
    let first = {
        let mut events = messages(1..=5);
        events.extend([answer_in_thread(1), answer_in_thread(2)]);
        events.extend(messages(6..=20));
        answer(false, None, events)
    };
    let after_the_expiry = {
        let mut events = messages(10..=20);
        events.push(answer_in_thread(3));
        answer(true, Some("p1"), events)
    };
    let after_a_hole = answer(true, Some("p2"), vec![answer_in_thread(4)]);
    let server = server(vec![first, after_the_expiry, after_a_hole]).await;
    let client = client(&server).await;
    sync(&client).await;
    let event_cache = client.event_cache().unwrap();
    let (cache, _handles) = event_cache.room(&room()).await.unwrap();
    let (thread, _handles) = event_cache
        .thread(&room(), &owned_event_id!("$m1"))
        .await
        .unwrap();
    // The conversation is open, and the thread beside it.
    let (_events, _open) = cache.subscribe().await.unwrap();
    let (_events, _open_thread) = thread.subscribe().await.unwrap();
    assert_eq!(held_in_thread(&thread).await, ["$r1", "$r2"]);

    sync(&client).await;
    assert_eq!(
        held_in_thread(&thread).await,
        ["$r1", "$r2", "$r3"],
        "the thread, after the answer that goes on"
    );
    assert_eq!(
        held(&cache).await.len(),
        23,
        "the room, after the answer that goes on"
    );

    sync(&client).await;
    assert_eq!(
        held_in_thread(&thread).await,
        ["$r4"],
        "the thread, after the answer after a hole"
    );
}

/// What the send queue put in and the sync has not brought goes behind an answer that goes
/// on from what the device holds: the server has everything after that answer's oldest
/// event in it, and the user's message is not among it, so it came after. (Here the server
/// took the message after it made the answer.) Left where it was, the message would have
/// stood above the friend's messages that came again, 12 to 30.
///
/// But an answer whose oldest event is one the send queue put in, and the sync has not
/// brought, is not taken to go on from it: the send queue put it in at the end without
/// knowing what came before it on the server (the friend may have written in between), so
/// there can be a hole before it. (Seen with the conversation closed: an open one keeps
/// what it holds before a hole, and has it filled.)
#[tokio::test(flavor = "multi_thread")]
async fn what_the_send_queue_put_in_goes_behind_an_answer_that_goes_on() {
    let after_the_expiry = {
        let mut events = messages(12..=30);
        events.push(message(31));
        answer(true, Some("p1"), events)
    };
    let mine = event(ME, "$mine1", json!({ "msgtype": "m.text", "body": "mine" }));
    let from_mine = answer(true, Some("p2"), vec![mine, message(32)]);
    let server = server(vec![first_answer(), after_the_expiry, from_mine]).await;
    let client = client(&server).await;
    sync(&client).await;
    let (cache, _handles) = client.event_cache().unwrap().room(&room()).await.unwrap();
    let (_events, open) = cache.subscribe().await.unwrap();

    client
        .get_room(&room())
        .unwrap()
        .send_queue()
        .send(RoomMessageEventContent::text_plain("mine").into())
        .await
        .unwrap();
    let mut with_mine = m(1..=30);
    with_mine.push("$mine1".to_owned());
    eventually("the send queue's message in the cache", async || {
        held(&cache).await == with_mine
    })
    .await;

    sync(&client).await;
    let mut expected = m(1..=31);
    expected.push("$mine1".to_owned());
    assert_eq!(
        held(&cache).await,
        expected,
        "after the answer that goes on"
    );
    assert_eq!(
        gaps(&cache).await,
        0,
        "a gap before the answer that goes on"
    );

    drop(open);
    sync(&client).await;
    assert_eq!(
        held(&cache).await,
        ["$mine1", "$m32"],
        "after the answer that begins with the send queue's message"
    );
}

/// An answer whose events that the device holds are all the user's own is not taken to go
/// on from them either, as the SDK's deduplicator does not take such an answer to be all
/// known: the send queue puts those in, and once the app is started anew, what it put in
/// can no longer be told from what the sync brought. (Seen with the conversation closed, as
/// above.)
#[tokio::test(flavor = "multi_thread")]
async fn a_limited_answer_that_goes_on_from_the_users_own_alone_is_after_a_hole() {
    let own = |n: usize| {
        event(
            ME,
            &format!("$own{n}"),
            json!({ "msgtype": "m.text", "body": format!("own {n}") }),
        )
    };
    let first = {
        let mut events = messages(1..=30);
        events.extend([own(1), own(2)]);
        answer(false, None, events)
    };
    let from_own = answer(true, Some("p1"), vec![own(1), own(2), message(31)]);
    let server = server(vec![first, from_own]).await;
    let client = client(&server).await;
    sync(&client).await;
    let (cache, _handles) = client.event_cache().unwrap().room(&room()).await.unwrap();
    let (_events, open) = cache.subscribe().await.unwrap();
    assert_eq!(held(&cache).await.len(), 32);

    drop(open);
    sync(&client).await;
    assert_eq!(held(&cache).await, ["$own1", "$own2", "$m31"]);
}

/// The user's own message `$own{n}`.
fn own(n: usize) -> Value {
    event(
        ME,
        &format!("$own{n}"),
        json!({ "msgtype": "m.text", "body": format!("own {n}") }),
    )
}

/// The user's own messages `$own{n}` for each `n` of `range`, newest first, as `/messages`
/// gives them going back.
fn own_back(range: std::ops::RangeInclusive<usize>) -> Vec<Value> {
    range.rev().map(own).collect()
}

/// `$own{n}` for each `n` of `range`, as `ids` gives them.
fn o(range: std::ops::RangeInclusive<usize>) -> Vec<String> {
    range.map(|n| format!("$own{n}")).collect()
}

/// The room's creation as its first event in `/messages`.
fn creation() -> Value {
    json!({
        "type": "m.room.create", "state_key": "", "sender": ME, "event_id": "$created",
        "origin_server_ts": 1_700_000_000_000_u64, "content": { "room_version": "11" },
    })
}

/// Has `server` answer `/messages` going back from each token of `pages` with its events,
/// newest first, and the token to go on from (none at the start of the room).
async fn history(server: &MockServer, pages: Vec<(&str, Vec<Value>, Option<&str>)>) {
    history_after(server, pages, Duration::ZERO).await;
}

/// [`history`], each page answered `after` it was asked for.
async fn history_after(
    server: &MockServer,
    pages: Vec<(&str, Vec<Value>, Option<&str>)>,
    after: Duration,
) {
    for (from, chunk, end) in pages {
        let mut body = json!({ "start": from, "chunk": chunk });
        if let Some(end) = end {
            body["end"] = json!(end);
        }
        Mock::given(method("GET"))
            .and(path_regex(r"^/_matrix/client/v3/rooms/[^/]+/messages$"))
            .and(query_param("from", from))
            .respond_with(
                ResponseTemplate::new(200)
                    .set_body_json(body)
                    .set_delay(after),
            )
            .mount(server)
            .await;
    }
}

/// The tokens `/messages` was asked to go back from, in order.
async fn paged_from(server: &MockServer) -> Vec<String> {
    server
        .received_requests()
        .await
        .unwrap()
        .iter()
        .filter(|request| request.url.path().ends_with("/messages"))
        .filter_map(|request| {
            request
                .url
                .query_pairs()
                .find(|(name, _)| name == "from")
                .map(|(_, from)| from.into_owned())
        })
        .collect()
}

/// Pages the room back until its start, at most ten times, and says after each page whether
/// what is held is in the room's order: its creation, then `$own0`, `$own1`, ...
async fn page_back_to_the_start(cache: &RoomEventCache) -> Vec<String> {
    let rank = |id: &str| match id {
        "$created" => Some(0),
        _ => id
            .strip_prefix("$own")
            .and_then(|n| n.parse::<usize>().ok())
            .map(|n| n + 1),
    };
    for _ in 0..10 {
        let outcome = cache.pagination().run_backwards_once(30).await.unwrap();
        let held = held(cache).await;
        let ranks: Vec<_> = held.iter().map(|id| rank(id)).collect();
        assert!(ranks.is_sorted(), "out of order: {held:?}");
        if outcome.reached_start {
            return held;
        }
    }
    panic!("the start was never reached: {:?}", held(cache).await);
}

/// A room opened from the list. The list's answer brought the user's newest message alone,
/// limited, with a token to page back from before it; the room's own subscription then
/// brought its newest twenty, limited too, with a token from before those. The first gap
/// stood before the second, with nothing between them: the newest message had moved behind
/// the second gap with the rest of the twenty. Paging back filled the second gap to the
/// room's start, and then the first: the whole room a second time, and the user's own
/// messages, which the SDK's deduplicator does not take for all known, went to the place of
/// that first gap, before the start of the room: "line 1" to "line 39" above the room's
/// creation (the web's "scrolling back goes on past a stretch of history that has nothing to
/// show", 2026-12-03). A gap right before another one is nothing the other does not cover.
#[tokio::test(flavor = "multi_thread")]
async fn paging_back_a_room_opened_from_the_list_ends_at_its_start() {
    let from_the_list = answer(true, Some("before40"), vec![own(40)]);
    let subscribed = answer(true, Some("before21"), (21..=40).map(own).collect());
    let server = server(vec![from_the_list, subscribed]).await;
    let mut start = own_back(0..=10);
    start.push(creation());
    history(
        &server,
        vec![
            ("before21", own_back(11..=20), Some("before11")),
            ("before11", start, None),
            ("before40", own_back(10..=39), Some("before10")),
        ],
    )
    .await;
    let client = client(&server).await;
    sync(&client).await;
    let (cache, _handles) = client.event_cache().unwrap().room(&room()).await.unwrap();
    let (_events, _open) = cache.subscribe().await.unwrap();
    sync(&client).await;

    let held = page_back_to_the_start(&cache).await;
    let mut wanted = vec!["$created".to_owned()];
    wanted.extend(o(0..=40));
    assert_eq!(held, wanted);
    assert_eq!(paged_from(&server).await, ["before21", "before11"]);
}

/// The same where the first gap had been paged back some way before the subscription's
/// answer came: one message stood between the two gaps, the oldest that the subscription
/// brought again (`$own20`). Paging back over the second gap took it from there, and the two
/// gaps were next to each other again; the first was paged once more after the start.
/// Whether the page that took it reached the start or not.
#[tokio::test(flavor = "multi_thread")]
async fn paging_back_ends_at_the_start_when_a_page_leaves_two_gaps_together() {
    for reaches_start in [false, true] {
        let from_the_list = answer(true, Some("before40"), vec![own(40)]);
        let subscribed = answer(true, Some("before21"), (21..=40).map(own).collect());
        let server = server(vec![from_the_list, subscribed]).await;
        let mut start = own_back(0..=if reaches_start { 20 } else { 10 });
        start.push(creation());
        let mut pages = vec![("before40", own_back(20..=39), Some("before20"))];
        if reaches_start {
            pages.push(("before21", start, None));
        } else {
            pages.push(("before21", own_back(11..=20), Some("before11")));
            pages.push(("before11", start, None));
        }
        pages.push(("before20", own_back(1..=19), Some("before1")));
        history(&server, pages).await;
        let client = client(&server).await;
        sync(&client).await;
        let (cache, _handles) = client.event_cache().unwrap().room(&room()).await.unwrap();
        let (_events, _open) = cache.subscribe().await.unwrap();
        let first = cache.pagination().run_backwards_once(20).await.unwrap();
        assert!(!first.reached_start);
        sync(&client).await;

        let held = page_back_to_the_start(&cache).await;
        let mut wanted = vec!["$created".to_owned()];
        wanted.extend(o(0..=40));
        assert_eq!(
            held, wanted,
            "reaching the start in one page: {reaches_start}"
        );
        let mut asked = vec!["before40", "before21"];
        if !reaches_start {
            asked.push("before11");
        }
        assert_eq!(
            paged_from(&server).await,
            asked,
            "reaching the start in one page: {reaches_start}"
        );
    }
}

/// A reply to `$m1` from the given sender, as it comes in a sync.
fn thread_reply(n: usize, sender: &str) -> Value {
    let mut reply = answer_in_thread(n);
    reply["sender"] = json!(sender);
    reply
}

/// Serve our own `$m1` separately and the pages of `/relations` newest first.
/// Each page gives the token to ask from, the events and the next token, if any.
async fn thread_history(server: &MockServer, pages: Vec<(&str, Vec<Value>, Option<&str>)>) {
    let mut root = message(1);
    root["sender"] = json!(ME);
    root["room_id"] = json!(room());
    Mock::given(method("GET"))
        .and(path_regex(
            r"^/_matrix/client/v3/rooms/[^/]+/event/(\$|%24)m1$",
        ))
        .respond_with(ResponseTemplate::new(200).set_body_json(root))
        .mount(server)
        .await;

    for (from, mut chunk, next) in pages {
        for event in &mut chunk {
            event["room_id"] = json!(room());
        }
        let mut page = json!({ "chunk": chunk });
        if let Some(next) = next {
            page["next_batch"] = json!(next);
        }
        Mock::given(method("GET"))
            .and(path_regex(
                r"^/_matrix/client/v1/rooms/[^/]+/relations/(\$|%24)m1$",
            ))
            .and(query_param("from", from))
            .respond_with(ResponseTemplate::new(200).set_body_json(page))
            .mount(server)
            .await;
    }
}

/// The tokens the thread asked to go back from, in order.
async fn thread_paged_from(server: &MockServer) -> Vec<String> {
    let requests = server.received_requests().await.unwrap();
    requests
        .iter()
        .filter(|request| request.url.path().contains("/relations/"))
        .map(|request| {
            request
                .url
                .query_pairs()
                .find(|(k, _)| k == "from")
                .unwrap()
                .1
                .into_owned()
        })
        .collect()
}

/// Reopen pagination between steps. A handle remembering that it reached the
/// start must not hide an obsolete gap in the cache from this check. A step
/// can load a chunk from the store without making a network request.
async fn page_thread_to_root(thread: &ThreadEventCache, size: u16, expected: &[&str]) {
    for _ in 0..10 {
        let page = thread.pagination().run_backwards_once(size).await.unwrap();
        let held = held_in_thread(thread).await;
        let visible: Vec<_> = held.iter().map(String::as_str).collect();
        assert!(
            !visible.is_empty() && expected.ends_with(&visible),
            "{held:?}"
        );
        if page.reached_start {
            assert_eq!(visible, expected);
            let again = thread.pagination().run_backwards_once(size).await.unwrap();
            assert!(again.reached_start && again.events.is_empty());
            assert_eq!(held_in_thread(thread).await, held);
            return;
        }
    }
    panic!("still paging after ten steps");
}

/// The room list brought only the last answer in a thread. Opening the room brought
/// the last two. The token before the last answer now points into material we have.
/// Even on a fresh pagination handle it must never move that material above the root.
#[tokio::test(flavor = "multi_thread")]
async fn paging_back_a_thread_opened_from_the_list_stops_at_its_root() {
    let mine = |n| thread_reply(n, ME);
    let server = server(vec![
        answer(true, Some("before3"), vec![mine(3)]),
        answer(true, Some("before2"), vec![mine(2), mine(3)]),
    ])
    .await;
    thread_history(
        &server,
        vec![
            ("before2", vec![mine(1)], None),
            ("before3", vec![mine(2)], Some("before2")),
        ],
    )
    .await;

    let client = client(&server).await;
    sync(&client).await;
    let (thread, _handles) = client
        .event_cache()
        .unwrap()
        .thread(&room(), &owned_event_id!("$m1"))
        .await
        .unwrap();
    let (_events, _open) = thread.subscribe().await.unwrap();
    assert_eq!(held_in_thread(&thread).await, ["$r3"]);
    sync(&client).await;
    assert_eq!(held_in_thread(&thread).await, ["$r2", "$r3"]);

    page_thread_to_root(&thread, 1, &["$m1", "$r1", "$r2", "$r3"]).await;
    assert_eq!(thread_paged_from(&server).await, ["before2"]);
}

/// A limited sync skips from answer 2 to 5. Bringing 4 and 5 together covers the
/// token before 5, but 3 is still missing. Going back one answer at a time must
/// fill that hole and still reach 1, even when the page containing 2 is a repeat.
/// The cache keeps a friend's duplicate in place and moves our own into the page.
#[tokio::test(flavor = "multi_thread")]
async fn paging_back_an_overlapping_thread_still_fetches_missing_answers() {
    for second_sender in [ME, FRIEND] {
        let reply = |n| thread_reply(n, if n == 2 { second_sender } else { ME });
        let server = server(vec![
            answer(true, Some("before2"), vec![reply(2)]),
            answer(true, Some("before5"), vec![reply(5)]),
            answer(true, Some("before4"), vec![reply(4), reply(5)]),
        ])
        .await;

        // Serve even the obsolete token so a replay shows up in the order or
        // request count. Both tokens before 2 lead to 1. Only one is needed.
        thread_history(
            &server,
            vec![
                ("before5", vec![reply(4)], Some("before4")),
                ("before4", vec![reply(3)], Some("before3")),
                ("before3", vec![reply(2)], Some("older")),
                ("before2", vec![reply(1)], None),
                ("older", vec![reply(1)], None),
            ],
        )
        .await;

        let client = client(&server).await;
        sync(&client).await;
        let (thread, _handles) = client
            .event_cache()
            .unwrap()
            .thread(&room(), &owned_event_id!("$m1"))
            .await
            .unwrap();
        let (_events, _open) = thread.subscribe().await.unwrap();
        assert_eq!(held_in_thread(&thread).await, ["$r2"]);
        sync(&client).await;
        assert_eq!(held_in_thread(&thread).await, ["$r5"]);
        sync(&client).await;
        assert_eq!(held_in_thread(&thread).await, ["$r4", "$r5"]);

        page_thread_to_root(&thread, 1, &["$m1", "$r1", "$r2", "$r3", "$r4", "$r5"]).await;

        let from = thread_paged_from(&server).await;
        assert_eq!(from.len(), 3, "{second_sender}: {from:?}");
        assert_eq!(&from[..2], ["before4", "before3"]);
        assert!(matches!(from[2].as_str(), "before2" | "older"));
    }
}

/// The page containing the root also brings back answer 2. Taking its old
/// copy out of storage leaves its token immediately before the root. Nothing
/// precedes the root, even if the old token would still return answer 1.
#[tokio::test(flavor = "multi_thread")]
async fn paging_back_a_thread_stops_when_the_last_page_removes_the_intervening_answer() {
    let mine = |n| thread_reply(n, ME);
    let server = server(vec![
        answer(true, Some("before2"), vec![mine(2)]),
        answer(true, Some("before4"), vec![mine(4)]),
    ])
    .await;
    thread_history(
        &server,
        vec![
            ("before4", vec![mine(3), mine(2), mine(1)], None),
            ("before2", vec![mine(1)], None),
        ],
    )
    .await;
    let client = client(&server).await;
    sync(&client).await;
    let (thread, _handles) = client
        .event_cache()
        .unwrap()
        .thread(&room(), &owned_event_id!("$m1"))
        .await
        .unwrap();
    let (_events, _open) = thread.subscribe().await.unwrap();
    assert_eq!(held_in_thread(&thread).await, ["$r2"]);
    sync(&client).await;
    assert_eq!(held_in_thread(&thread).await, ["$r4"]);

    page_thread_to_root(&thread, 3, &["$m1", "$r1", "$r2", "$r3", "$r4"]).await;
    assert_eq!(thread_paged_from(&server).await, ["before4"]);
}

/// Each limited sync stores one reply behind its own gap. The last page
/// brings back replies 7 through 2 and adds 1. Removing the older copies
/// leaves more than four empty chunks and their gaps before the root.
#[tokio::test(flavor = "multi_thread")]
async fn paging_back_a_thread_stops_at_the_root_past_many_empty_chunks() {
    let mine = |n| thread_reply(n, ME);
    let tokens: Vec<_> = (2..=8).map(|n| format!("before{n}")).collect();
    let mut answers = Vec::new();
    let mut pages = Vec::new();
    for (n, token) in (2..=8).zip(&tokens) {
        answers.push(answer(true, Some(token.as_str()), vec![mine(n)]));
        // Even a stale request gets a valid response, newest first.
        pages.push((token.as_str(), (1..n).rev().map(mine).collect(), None));
    }
    let server = server(answers).await;
    thread_history(&server, pages).await;
    let client = client(&server).await;
    sync(&client).await;
    let (thread, _handles) = client
        .event_cache()
        .unwrap()
        .thread(&room(), &owned_event_id!("$m1"))
        .await
        .unwrap();
    let (_events, _open) = thread.subscribe().await.unwrap();
    assert_eq!(held_in_thread(&thread).await, ["$r2"]);
    for n in 3..=8 {
        sync(&client).await;
        assert_eq!(held_in_thread(&thread).await, [format!("$r{n}")]);
    }

    let expected = [
        "$m1", "$r1", "$r2", "$r3", "$r4", "$r5", "$r6", "$r7", "$r8",
    ];
    page_thread_to_root(&thread, 7, &expected).await;
    assert_eq!(thread_paged_from(&server).await, ["before8"]);
}

/// The next limited window still includes the root and a friend's answer.
/// It continues the open room, so the thread keeps its chunks in memory.
/// The room token points before the root. There is no thread history there.
#[tokio::test(flavor = "multi_thread")]
async fn paging_back_a_thread_skips_the_room_token_before_its_root_in_memory() {
    let mut root = message(1);
    root["sender"] = json!(ME);
    let first = answer(
        false,
        None,
        vec![message(0), root.clone(), thread_reply(1, FRIEND)],
    );
    let next = answer(
        true,
        Some("beforeRoot"),
        vec![root, thread_reply(1, FRIEND), thread_reply(2, ME)],
    );
    let server = server(vec![first, next]).await;
    // Answer a redundant request normally so only the request count exposes it.
    thread_history(&server, vec![("beforeRoot", vec![], None)]).await;
    let client = client(&server).await;
    sync(&client).await;
    let cache = client.event_cache().unwrap();
    let (room_cache, _room_handles) = cache.room(&room()).await.unwrap();
    let (thread, _thread_handles) = cache
        .thread(&room(), &owned_event_id!("$m1"))
        .await
        .unwrap();
    let (_events, _room_open) = room_cache.subscribe().await.unwrap();
    let (_answers, _thread_open) = thread.subscribe().await.unwrap();
    assert_eq!(held_in_thread(&thread).await, ["$r1"]);

    sync(&client).await;
    assert_eq!(held(&room_cache).await, ["$m0", "$m1", "$r1", "$r2"]);
    assert_eq!(gaps(&room_cache).await, 0);
    let expected = ["$m1", "$r1", "$r2"];
    assert_eq!(held_in_thread(&thread).await, expected);

    page_thread_to_root(&thread, 1, &expected).await;
    let requested = thread_paged_from(&server).await;
    assert!(
        requested.is_empty(),
        "paged before the root from {requested:?}"
    );
}

/// There is no token before the first two answers. A later sync skips
/// answer 3. Paging back brings 3, then a repeat of the friend's answer 2.
/// Reaching the oldest stored answers still leaves the root to show.
#[tokio::test(flavor = "multi_thread")]
async fn paging_back_a_thread_reaches_the_root_after_a_duplicate_page_without_an_older_gap() {
    let mut root = message(1);
    root["sender"] = json!(ME);
    let first = vec![root, answer_in_thread(1), answer_in_thread(2)];
    let server = server(vec![
        answer(false, None, first),
        answer(true, Some("before4"), vec![answer_in_thread(4)]),
    ])
    .await;
    thread_history(
        &server,
        vec![
            ("before4", vec![answer_in_thread(3)], Some("before3")),
            ("before3", vec![answer_in_thread(2)], Some("before2")),
            ("before2", vec![answer_in_thread(1)], None),
        ],
    )
    .await;

    let client = client(&server).await;
    sync(&client).await;
    let (thread, _handles) = client
        .event_cache()
        .unwrap()
        .thread(&room(), &owned_event_id!("$m1"))
        .await
        .unwrap();
    let (_events, _open) = thread.subscribe().await.unwrap();
    assert_eq!(held_in_thread(&thread).await, ["$r1", "$r2"]);
    sync(&client).await;
    assert_eq!(held_in_thread(&thread).await, ["$r4"]);

    page_thread_to_root(&thread, 1, &["$m1", "$r1", "$r2", "$r3", "$r4"]).await;
    // The cache can reuse the oldest answers or finish the server's pages.
    let from = thread_paged_from(&server).await;
    assert!(
        from == ["before4", "before3"] || from == ["before4", "before3", "before2"],
        "{from:?}"
    );
}

/// The friend's messages `$m{n}` for each `n` of `range`, newest first, as `/messages` gives
/// them going back.
fn messages_back(range: std::ops::RangeInclusive<usize>) -> Vec<Value> {
    range.rev().map(message).collect()
}

/// What the cache told the open conversation, from `open`, all of it there is now.
fn told(open: &mut Subscriber<RoomEventCacheUpdate>) -> Vec<VectorDiff<TimelineEvent>> {
    told_apart(open).into_iter().flatten().collect()
}

/// [`told`], one list for each time it was told something.
fn told_apart(open: &mut Subscriber<RoomEventCacheUpdate>) -> Vec<Vec<VectorDiff<TimelineEvent>>> {
    let mut told = Vec::new();
    while let Ok(update) = open.try_recv() {
        if let RoomEventCacheUpdate::UpdateTimelineEvents(update) = update {
            told.push(update.diffs);
        }
    }
    told
}

/// A burst into the room that is open: thirty messages between two answers of the sync, of
/// which the room's subscription brings the newest twenty (41 to 60), limited, with a token
/// from before them. The cache let go of all it held but those twenty: the conversation on
/// screen showed them alone, and the reader, who was further up, lost their place and what
/// they had loaded (the web's tail window test, 2026-12-03). The cache of a room that is open
/// keeps what it holds, and fills the hole from the server: one page, from before message 41,
/// that comes down to message 30 and further, to what is held. The held messages stay where
/// they are, and that page is the last asked for. Also where the reader had gone up to the
/// room's start before: the cache said so to every page asked for, and would have said it to
/// the filling too. The conversation hears of it all at once, when the hole is filled: told
/// of the twenty first, it showed them right under message 30 for a moment, with the line
/// above what is new over them, and a reader at the end saw that line (Android's
/// `UnreadAwayTest`, 2026-12-04).
#[tokio::test(flavor = "multi_thread")]
async fn a_burst_into_the_open_room_keeps_what_it_holds() {
    for at_the_start in [false, true] {
        let burst = answer(true, Some("before41"), messages(41..=60));
        let server = server(vec![first_answer(), burst]).await;
        let mut down_to_what_is_held = messages_back(31..=40);
        down_to_what_is_held.extend(messages_back(11..=30));
        history_after(
            &server,
            vec![("before41", down_to_what_is_held, Some("before11"))],
            Duration::from_millis(500),
        )
        .await;
        let client = client(&server).await;
        sync(&client).await;
        let (cache, _handles) = client.event_cache().unwrap().room(&room()).await.unwrap();
        let (_events, mut open) = cache.subscribe().await.unwrap();
        if at_the_start {
            let outcome = cache.pagination().run_backwards_once(30).await.unwrap();
            assert!(outcome.reached_start);
            told(&mut open);
        }

        sync(&client).await;
        assert_eq!(
            told_apart(&mut open).len(),
            0,
            "told before the hole was filled"
        );
        let mut updates = Vec::new();
        eventually("the conversation told", async || {
            updates.extend(told_apart(&mut open));
            !updates.is_empty()
        })
        .await;
        assert_eq!(held(&cache).await, m(1..=60));
        assert_eq!(gaps(&cache).await, 0, "at the start: {at_the_start}");
        assert_eq!(
            paged_from(&server).await,
            ["before41"],
            "at the start: {at_the_start}"
        );
        // The conversation was told of the twenty after what it holds, and of the ten that
        // went in between, at once: nothing taken out, nothing made anew.
        assert_eq!(
            updates.len(),
            1,
            "at the start: {at_the_start}: {updates:?}"
        );
        assert!(
            updates[0]
                .iter()
                .all(|diff| matches!(diff, VectorDiff::Append { .. } | VectorDiff::Insert { .. })),
            "at the start: {at_the_start}: {updates:?}"
        );
        if at_the_start {
            let outcome = cache.pagination().run_backwards_once(30).await.unwrap();
            assert!(outcome.reached_start, "the start no longer reached");
            assert_eq!(paged_from(&server).await, ["before41"]);
        }
    }
}

/// A hole longer than the filling asks for, five pages of thirty (a long time without a sync
/// in a busy room): the cache gives up on it, and lets go of what it held before it, as for a
/// room that is not open. The conversation then shows what came, and pages back from there.
#[tokio::test(flavor = "multi_thread")]
async fn a_hole_too_long_to_fill_lets_go_of_what_is_held() {
    let burst = answer(true, Some("p0"), messages(1001..=1020));
    let server = server(vec![first_answer(), burst]).await;
    let pages: Vec<(String, Vec<Value>, String)> = (0..6_usize)
        .map(|n| {
            let newest = 1000 - 30 * n;
            (
                format!("p{n}"),
                messages_back(newest - 29..=newest),
                format!("p{}", n + 1),
            )
        })
        .collect();
    history(
        &server,
        pages
            .iter()
            .map(|(from, chunk, end)| (from.as_str(), chunk.clone(), Some(end.as_str())))
            .collect(),
    )
    .await;
    let client = client(&server).await;
    sync(&client).await;
    let (cache, _handles) = client.event_cache().unwrap().room(&room()).await.unwrap();
    let (_events, mut open) = cache.subscribe().await.unwrap();

    sync(&client).await;
    eventually("what was held let go of", async || {
        held(&cache).await == m(1001..=1020)
    })
    .await;
    assert_eq!(paged_from(&server).await, ["p0", "p1", "p2", "p3", "p4"]);
    assert!(
        told(&mut open)
            .iter()
            .any(|diff| matches!(diff, VectorDiff::Clear)),
        "the conversation was not told"
    );
}

/// Where the hole takes longer to fill than the conversation waits (two seconds; here the
/// page comes after three), it is told what came, and then what goes in between.
#[tokio::test(flavor = "multi_thread")]
async fn a_hole_slow_to_fill_holds_back_what_came_for_two_seconds() {
    let burst = answer(true, Some("before41"), messages(41..=60));
    let server = server(vec![first_answer(), burst]).await;
    let mut down_to_what_is_held = messages_back(31..=40);
    down_to_what_is_held.extend(messages_back(11..=30));
    history_after(
        &server,
        vec![("before41", down_to_what_is_held, Some("before11"))],
        Duration::from_secs(3),
    )
    .await;
    let client = client(&server).await;
    sync(&client).await;
    let (cache, _handles) = client.event_cache().unwrap().room(&room()).await.unwrap();
    let (_events, mut open) = cache.subscribe().await.unwrap();

    sync(&client).await;
    let asked = std::time::Instant::now();
    let mut updates = Vec::new();
    eventually("told what came", async || {
        updates.extend(told_apart(&mut open));
        !updates.is_empty()
    })
    .await;
    let waited = asked.elapsed();
    assert!(
        waited > Duration::from_millis(1500) && waited < Duration::from_millis(2900),
        "told after {waited:?}"
    );
    // What came, at the end.
    assert!(
        updates.concat().iter().all(|diff| matches!(
            diff,
            VectorDiff::Append { .. } | VectorDiff::PushBack { .. }
        )),
        "{updates:?}"
    );
    eventually("the hole filled", async || {
        updates.extend(told_apart(&mut open));
        held(&cache).await == m(1..=60) && updates.len() > 1
    })
    .await;
}

/// Waits until `check` holds, for at most five seconds.
async fn eventually(what: &str, mut check: impl AsyncFnMut() -> bool) {
    for _ in 0..100 {
        if check().await {
            return;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("{what} did not come about");
}

/// The initial sync delivered both replies but no token or gap. The
/// newest page repeats just the second reply and points to the first.
/// Keep their order even when we have to start paging without a token.
#[tokio::test(flavor = "multi_thread")]
async fn paging_back_a_thread_with_no_initial_token_keeps_order_and_shows_the_root() {
    let mut root = message(1);
    root["sender"] = json!(ME);
    let first = vec![root, answer_in_thread(1), answer_in_thread(2)];
    let server = server(vec![answer(false, None, first)]).await;
    thread_history(&server, vec![("before2", vec![answer_in_thread(1)], None)]).await;
    let mut latest = answer_in_thread(2);
    latest["room_id"] = json!(room());
    Mock::given(method("GET"))
        .and(path_regex(
            r"^/_matrix/client/v1/rooms/[^/]+/relations/(\$|%24)m1$",
        ))
        .and(wiremock::matchers::query_param_is_missing("from"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_json(json!({ "chunk": [latest], "next_batch": "before2" })),
        )
        .mount(&server)
        .await;

    let client = client(&server).await;
    sync(&client).await;
    let (thread, _handles) = client
        .event_cache()
        .unwrap()
        .thread(&room(), &owned_event_id!("$m1"))
        .await
        .unwrap();
    let (_events, _open) = thread.subscribe().await.unwrap();
    assert_eq!(held_in_thread(&thread).await, ["$r1", "$r2"]);
    page_thread_to_root(&thread, 1, &["$m1", "$r1", "$r2"]).await;
    let from: Vec<Option<String>> = server
        .received_requests()
        .await
        .unwrap()
        .iter()
        .filter(|request| request.url.path().contains("/relations/"))
        .map(|request| {
            request
                .url
                .query_pairs()
                .find(|(k, _)| k == "from")
                .map(|(_, v)| v.into_owned())
        })
        .collect();
    assert!(
        from == [None] || from == [None, Some("before2".to_owned())],
        "{from:?}"
    );
}

/// The first page is empty with an advancing token. The next repeats the newest answer.
#[tokio::test(flavor = "multi_thread")]
async fn paging_back_after_an_empty_first_page_without_an_initial_token() {
    let mut root = message(1);
    root["sender"] = json!(ME);
    let first = vec![root, answer_in_thread(1), answer_in_thread(2)];
    let server = server(vec![answer(false, None, first)]).await;
    thread_history(
        &server,
        vec![
            ("before3", vec![answer_in_thread(2)], Some("before2")),
            ("before2", vec![answer_in_thread(1)], None),
        ],
    )
    .await;
    Mock::given(method("GET"))
        .and(path_regex(
            r"^/_matrix/client/v1/rooms/[^/]+/relations/(\$|%24)m1$",
        ))
        .and(wiremock::matchers::query_param_is_missing("from"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_json(json!({ "chunk": [], "next_batch": "before3" })),
        )
        .mount(&server)
        .await;

    let client = client(&server).await;
    sync(&client).await;
    let (thread, _handles) = client
        .event_cache()
        .unwrap()
        .thread(&room(), &owned_event_id!("$m1"))
        .await
        .unwrap();
    let (_events, _open) = thread.subscribe().await.unwrap();
    assert_eq!(held_in_thread(&thread).await, ["$r1", "$r2"]);
    page_thread_to_root(&thread, 1, &["$m1", "$r1", "$r2"]).await;
    let from: Vec<Option<String>> = server
        .received_requests()
        .await
        .unwrap()
        .iter()
        .filter(|request| request.url.path().contains("/relations/"))
        .map(|request| {
            request
                .url
                .query_pairs()
                .find(|(k, _)| k == "from")
                .map(|(_, v)| v.into_owned())
        })
        .collect();
    assert!(
        from == [None, Some("before3".to_owned()), Some("before2".to_owned())],
        "{from:?}"
    );
}

/// The first page repeats an older answer than the latest one in the sync.
#[tokio::test(flavor = "multi_thread")]
async fn paging_back_without_an_initial_token_when_a_newer_reply_is_held() {
    let mut root = message(1);
    root["sender"] = json!(ME);
    let first = vec![root, answer_in_thread(1), answer_in_thread(2)];
    let server = server(vec![answer(false, None, first)]).await;
    thread_history(&server, vec![("before1", vec![], None)]).await;
    let mut latest = answer_in_thread(1);
    latest["room_id"] = json!(room());
    Mock::given(method("GET"))
        .and(path_regex(
            r"^/_matrix/client/v1/rooms/[^/]+/relations/(\$|%24)m1$",
        ))
        .and(wiremock::matchers::query_param_is_missing("from"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_json(json!({ "chunk": [latest], "next_batch": "before1" })),
        )
        .mount(&server)
        .await;

    let client = client(&server).await;
    sync(&client).await;
    let (thread, _handles) = client
        .event_cache()
        .unwrap()
        .thread(&room(), &owned_event_id!("$m1"))
        .await
        .unwrap();
    let (_events, _open) = thread.subscribe().await.unwrap();
    assert_eq!(held_in_thread(&thread).await, ["$r1", "$r2"]);
    page_thread_to_root(&thread, 1, &["$m1", "$r1", "$r2"]).await;
    let from: Vec<Option<String>> = server
        .received_requests()
        .await
        .unwrap()
        .iter()
        .filter(|request| request.url.path().contains("/relations/"))
        .map(|request| {
            request
                .url
                .query_pairs()
                .find(|(k, _)| k == "from")
                .map(|(_, v)| v.into_owned())
        })
        .collect();
    assert!(
        from == [None] || from == [None, Some("before1".to_owned())],
        "{from:?}"
    );
}

async fn without_from(server: &MockServer, mut chunk: Vec<Value>, next: &str) {
    for reply in &mut chunk {
        reply["room_id"] = json!(room());
    }
    Mock::given(method("GET"))
        .and(path_regex(
            r"^/_matrix/client/v1/rooms/[^/]+/relations/(\$|%24)m1$",
        ))
        .and(wiremock::matchers::query_param_is_missing("from"))
        .respond_with(
            ResponseTemplate::new(200).set_body_json(json!({ "chunk": chunk, "next_batch": next })),
        )
        .mount(server)
        .await;
}

/// Check each page size and distinguish a missing token from an empty one.
async fn asked_for(server: &MockServer, size: u16, expected: &[Option<&str>]) {
    let calls = server.received_requests().await.unwrap();
    let mut from = Vec::new();
    for call in calls
        .iter()
        .filter(|r| r.url.path().contains("/relations/"))
    {
        let fields = |key: &str| {
            call.url
                .query_pairs()
                .filter(|(k, _)| k == key)
                .map(|(_, v)| v.into_owned())
                .collect::<Vec<_>>()
        };
        assert_eq!(fields("limit"), [size.to_string()]);
        let mut tokens = fields("from");
        assert!(tokens.len() <= 1);
        from.push(tokens.pop());
    }
    assert_eq!(
        from.iter().map(Option::as_deref).collect::<Vec<_>>(),
        expected
    );
}

/// Sync delivers the root and some replies without a history token. A page
/// repeats a reply, sometimes after an empty page or alongside a new reply.
/// Expect the first request without a token, then each older page in order.
async fn check_repeated_replies(
    replies: Vec<Value>,
    initial: &[&str],
    newest: Vec<Value>,
    older: Vec<(&str, Vec<Value>, Option<&str>)>,
    size: u16,
    expected: &[&str],
) {
    let mut root = message(1);
    root["sender"] = json!(ME);
    let mut first = vec![root];
    first.extend(replies);
    let server = server(vec![answer(false, None, first)]).await;
    let mut tokens = vec![None];
    tokens.extend(older.iter().map(|(from, _, _)| Some(*from)));
    without_from(&server, newest, older[0].0).await;
    thread_history(&server, older).await;

    let client = client(&server).await;
    sync(&client).await;
    let (thread, _handles) = client
        .event_cache()
        .unwrap()
        .thread(&room(), &owned_event_id!("$m1"))
        .await
        .unwrap();
    let (_events, _open) = thread.subscribe().await.unwrap();
    assert_eq!(held_in_thread(&thread).await.as_slice(), initial);
    page_thread_to_root(&thread, size, expected).await;
    asked_for(&server, size, &tokens).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn paging_back_my_newest_reply_preserves_the_earlier_reply_without_a_token() {
    check_repeated_replies(
        vec![answer_in_thread(1), thread_reply(2, ME)],
        &["$r1", "$r2"],
        vec![thread_reply(2, ME)],
        vec![("before2", vec![answer_in_thread(1)], None)],
        1,
        &["$m1", "$r1", "$r2"],
    )
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn paging_back_a_new_reply_and_repeated_tail_stay_after_older_replies() {
    check_repeated_replies(
        vec![answer_in_thread(1), answer_in_thread(2)],
        &["$r1", "$r2"],
        vec![answer_in_thread(3), answer_in_thread(2)],
        vec![("before2", vec![answer_in_thread(1)], None)],
        2,
        &["$m1", "$r1", "$r2", "$r3"],
    )
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn paging_back_an_empty_first_page_then_an_older_repeat_keeps_the_root() {
    check_repeated_replies(
        vec![answer_in_thread(1), answer_in_thread(2)],
        &["$r1", "$r2"],
        vec![],
        vec![
            ("before2", vec![answer_in_thread(1)], Some("before1")),
            ("before1", vec![], None),
        ],
        1,
        &["$m1", "$r1", "$r2"],
    )
    .await;
}

/// A stale page repeats the middle reply. The earlier reply must stay before it.
#[tokio::test(flavor = "multi_thread")]
async fn paging_back_without_an_initial_token_when_an_interior_reply_repeats() {
    check_repeated_replies(
        vec![
            answer_in_thread(1),
            answer_in_thread(2),
            answer_in_thread(3),
        ],
        &["$r1", "$r2", "$r3"],
        vec![answer_in_thread(2)],
        vec![
            ("before2", vec![answer_in_thread(1)], Some("before1")),
            ("before1", vec![], None),
        ],
        1,
        &["$m1", "$r1", "$r2", "$r3"],
    )
    .await;
}

// Keep the thread open from its first reply. Sync in small gapless batches.
// The newest /relations response covers the last 50. The following page
// was already held and can cross the boundary between two storage chunks.
async fn held_before_last_fifty(n: usize) {
    let mut root = message(1);
    root["sender"] = json!(ME);
    let mut batches = vec![answer(false, None, vec![root, answer_in_thread(1)])];
    for start in (2..=n).step_by(32) {
        let events = (start..=(start + 31).min(n))
            .map(answer_in_thread)
            .collect();
        batches.push(answer(false, None, events));
    }
    let count = batches.len();
    let server = server(batches).await;
    let page = |end: usize| {
        ((end.saturating_sub(50) + 1)..=end)
            .rev()
            .map(answer_in_thread)
            .collect::<Vec<_>>()
    };
    without_from(&server, page(n), "second").await;
    thread_history(
        &server,
        vec![
            ("second", page(n - 50), Some("third")),
            ("third", page(n - 100), Some("fourth")),
            ("fourth", page(n - 150), None),
        ],
    )
    .await;
    let client = client(&server).await;
    sync(&client).await;
    let (thread, _handles) = client
        .event_cache()
        .unwrap()
        .thread(&room(), &owned_event_id!("$m1"))
        .await
        .unwrap();
    let (_events, _open) = thread.subscribe().await.unwrap();
    for _ in 1..count {
        sync(&client).await;
    }
    let mut ids = (1..=n).map(|i| format!("$r{i}")).collect::<Vec<_>>();
    assert_eq!(held_in_thread(&thread).await, ids);
    let order = [None, Some("second"), Some("third"), Some("fourth")];
    for i in 1..=4 {
        let step = thread.pagination().run_backwards_once(50).await.unwrap();
        asked_for(&server, 50, &order[..i]).await;
        if i == 4 {
            ids.insert(0, "$m1".to_owned());
        }
        let held = held_in_thread(&thread).await;
        assert_eq!(
            step.reached_start,
            i == 4,
            "step {i}, held {}, first {:?}",
            held.len(),
            held.first()
        );
        assert_eq!(held, ids);
    }
    let again = thread.pagination().run_backwards_once(50).await.unwrap();
    assert!(again.reached_start && again.events.is_empty());
    assert_eq!(held_in_thread(&thread).await, ids);
    asked_for(&server, 50, &order).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn one_chunk_before_the_last_fifty() {
    held_before_last_fifty(178).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn one_reply_over_a_chunk_before_the_last_fifty() {
    held_before_last_fifty(179).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn two_hundred_held_replies_before_the_root() {
    held_before_last_fifty(200).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn an_empty_page_then_a_late_repeat_and_an_unseen_older_reply() {
    let mut root = message(1);
    root["sender"] = json!(ME);
    let first = vec![root, answer_in_thread(2), answer_in_thread(3)];
    let server = server(vec![answer(false, None, first)]).await;
    without_from(&server, vec![], "second").await;
    thread_history(
        &server,
        vec![
            (
                "second",
                vec![answer_in_thread(2), answer_in_thread(1)],
                Some("third"),
            ),
            ("third", vec![], None),
        ],
    )
    .await;
    let client = client(&server).await;
    sync(&client).await;
    let (thread, _handles) = client
        .event_cache()
        .unwrap()
        .thread(&room(), &owned_event_id!("$m1"))
        .await
        .unwrap();
    let (_events, _open) = thread.subscribe().await.unwrap();
    assert_eq!(held_in_thread(&thread).await, ["$r2", "$r3"]);
    let order = [None, Some("second"), Some("third")];
    let first = thread.pagination().run_backwards_once(50).await.unwrap();
    asked_for(&server, 50, &order[..1]).await;
    assert!(!first.reached_start && first.events.is_empty());
    assert_eq!(held_in_thread(&thread).await, ["$r2", "$r3"]);
    let next = thread.pagination().run_backwards_once(50).await.unwrap();
    asked_for(&server, 50, &order[..2]).await;
    assert!(!next.reached_start);
    assert_eq!(held_in_thread(&thread).await, ["$r1", "$r2", "$r3"]);
    page_thread_to_root(&thread, 50, &["$m1", "$r1", "$r2", "$r3"]).await;
    asked_for(&server, 50, &order).await;
}

/// Keep the thread open across syncs. Each page must preserve every held
/// reply in order. Only the last page may insert the root and report start.
async fn check_held_slices(
    server: &MockServer,
    sync_count: usize,
    replies: usize,
    size: u16,
    from: &[Option<&str>],
    first_page_empty: bool,
) {
    let client = client(server).await;
    sync(&client).await;
    let (thread, _handles) = client
        .event_cache()
        .unwrap()
        .thread(&room(), &owned_event_id!("$m1"))
        .await
        .unwrap();
    let (_events, _open) = thread.subscribe().await.unwrap();
    for _ in 1..sync_count {
        sync(&client).await;
    }
    let mut ids = (1..=replies).map(|i| format!("$r{i}")).collect::<Vec<_>>();
    assert_eq!(held_in_thread(&thread).await, ids);
    for step in 1..=from.len() {
        let page = thread.pagination().run_backwards_once(size).await.unwrap();
        asked_for(server, size, &from[..step]).await;
        if step == 1 && first_page_empty {
            assert!(page.events.is_empty());
        }
        let last = step == from.len();
        if last {
            ids.insert(0, "$m1".to_owned());
        }
        assert_eq!(page.reached_start, last, "at page {step}");
        assert_eq!(held_in_thread(&thread).await, ids, "at page {step}");
    }
    let again = thread.pagination().run_backwards_once(size).await.unwrap();
    assert!(again.reached_start && again.events.is_empty());
    assert_eq!(held_in_thread(&thread).await, ids);
    asked_for(server, size, from).await;
}

/// A delayed first response repeats only my middle reply. It belongs
/// between the two replies from the other sender in the initial sync.
#[tokio::test(flavor = "multi_thread")]
async fn paging_back_my_repeated_middle_reply_keeps_both_neighbors() {
    let mut root = message(1);
    root["sender"] = json!(ME);
    let first = vec![
        root,
        answer_in_thread(1),
        thread_reply(2, ME),
        answer_in_thread(3),
    ];
    let server = server(vec![answer(false, None, first)]).await;
    without_from(&server, vec![thread_reply(2, ME)], "before2").await;
    thread_history(
        &server,
        vec![
            ("before2", vec![answer_in_thread(1)], Some("before1")),
            ("before1", vec![], None),
        ],
    )
    .await;
    let from = [None, Some("before2"), Some("before1")];
    check_held_slices(&server, 1, 3, 1, &from, false).await;
}

/// An empty page advances to a page containing only my newest reply.
/// Its 129 predecessors span more than one 128-item storage chunk.
#[tokio::test(flavor = "multi_thread")]
async fn paging_back_my_newest_reply_after_an_empty_page_keeps_129_earlier_replies() {
    let mut root = message(1);
    root["sender"] = json!(ME);
    let mut batches = vec![answer(false, None, vec![root, answer_in_thread(1)])];
    for start in (2..=129).step_by(32) {
        let replies = (start..start + 32).map(answer_in_thread).collect();
        batches.push(answer(false, None, replies));
    }
    batches.push(answer(false, None, vec![thread_reply(130, ME)]));
    let count = batches.len();
    let server = server(batches).await;
    let page = |start: usize, end: usize| {
        (start..=end)
            .rev()
            .map(answer_in_thread)
            .collect::<Vec<_>>()
    };
    without_from(&server, vec![], "before131").await;
    thread_history(
        &server,
        vec![
            ("before131", vec![thread_reply(130, ME)], Some("before130")),
            ("before130", page(80, 129), Some("before80")),
            ("before80", page(30, 79), Some("before30")),
            ("before30", page(1, 29), None),
        ],
    )
    .await;
    let from = [
        None,
        Some("before131"),
        Some("before130"),
        Some("before80"),
        Some("before30"),
    ];
    check_held_slices(&server, count, 130, 50, &from, true).await;
}

/// The list of rooms brought the last answer of a short thread; opening the room brought the
/// message the thread hangs under and all of its answers. Nothing of a thread comes before
/// that message: the thread is there to its start, and neither token before it is asked for.
#[tokio::test(flavor = "multi_thread")]
async fn a_thread_whose_message_came_with_its_answers_is_not_paged_back_past_it() {
    for sender in [ME, FRIEND] {
        let reply = |n| thread_reply(n, sender);
        let mut root = message(1);
        root["sender"] = json!(sender);
        let server = server(vec![
            answer(true, Some("before2"), vec![reply(2)]),
            answer(
                true,
                Some("before0"),
                vec![message(0), root, reply(1), reply(2)],
            ),
        ])
        .await;
        thread_history(
            &server,
            vec![("before2", vec![reply(1)], None), ("before0", vec![], None)],
        )
        .await;
        let client = client(&server).await;
        sync(&client).await;
        let (thread, _handles) = client
            .event_cache()
            .unwrap()
            .thread(&room(), &owned_event_id!("$m1"))
            .await
            .unwrap();
        let (_events, _open) = thread.subscribe().await.unwrap();
        assert_eq!(held_in_thread(&thread).await, ["$r2"]);
        sync(&client).await;
        page_thread_to_root(&thread, 50, &["$m1", "$r1", "$r2"]).await;
        let requested = thread_paged_from(&server).await;
        assert!(requested.is_empty(), "{sender}: {requested:?}");
    }
}

/// A store may still hold a thread as it was left before 2026-12-24: the user's own latest
/// answers above the message, with a gap before them. Read to its start, it comes in order.
#[tokio::test(flavor = "multi_thread")]
async fn a_thread_left_in_the_wrong_order_is_put_right_when_read_to_its_start() {
    let mine = |n| thread_reply(n, ME);
    let mut root = message(1);
    root["sender"] = json!(ME);
    // (The cache puts what a sync brings at the end, whatever it is.)
    let server = server(vec![
        answer(true, Some("before3"), vec![mine(3), mine(4)]),
        answer(false, None, vec![root, mine(1), mine(2)]),
    ])
    .await;
    thread_history(
        &server,
        vec![
            ("before3", vec![mine(2)], Some("before2")),
            ("before2", vec![mine(1)], None),
        ],
    )
    .await;
    let client = client(&server).await;
    sync(&client).await;
    let (thread, _handles) = client
        .event_cache()
        .unwrap()
        .thread(&room(), &owned_event_id!("$m1"))
        .await
        .unwrap();
    let (_events, _open) = thread.subscribe().await.unwrap();
    sync(&client).await;
    assert_eq!(
        held_in_thread(&thread).await,
        ["$r3", "$r4", "$m1", "$r1", "$r2"]
    );
    while !thread
        .pagination()
        .run_backwards_once(1)
        .await
        .unwrap()
        .reached_start
    {}
    assert_eq!(
        held_in_thread(&thread).await,
        ["$m1", "$r1", "$r2", "$r3", "$r4"]
    );
    assert_eq!(thread_paged_from(&server).await, ["before3", "before2"]);
}
