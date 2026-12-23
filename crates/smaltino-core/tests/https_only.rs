//! A released app takes servers over HTTPS only, but for one on the device itself; a
//! development or test build takes plain HTTP too (`transport.rs` in the core). Each way a
//! server's address comes in: typed, found through `.well-known`, reached by a redirect, and
//! kept from an earlier sign-in. A test program of its own: whether plain HTTP is allowed is
//! the process's, and these tests change it, one at a time.

use std::time::Duration;

use common::Proxy;
use serde_json::json;
use smaltino_core::{
    App, CallHandle, CallStatus, CallUpdate, Error, Membership, QrLogin, Session, StoreConfig,
    allow_plain_http, sign_in_ways,
};
use tokio::sync::{Mutex, MutexGuard, watch};
use wiremock::{
    Mock, MockServer, ResponseTemplate,
    matchers::{method, path},
};

mod common;

/// What the app says of a refused server, in every app (and here, without a table, in
/// English).
const NOT_SECURE: &str = "This server doesn't use a secure connection";

/// What the app says of a call refused for the same: its SFU, or the token service in front
/// of it, is on plain HTTP elsewhere.
const CALL_NOT_SECURE: &str = "Calls on this server don't use a secure connection";

/// A server elsewhere than on the device, on plain HTTP: under a name that never resolves
/// (RFC 2606), so that nothing could have been asked of it either way.
const ELSEWHERE: &str = "http://smaltino-lab.invalid:8008";

/// An SFU elsewhere than on the device, on plain WebSocket, likewise.
const SFU_ELSEWHERE: &str = "ws://smaltino-lab.invalid:7880/livekit/sfu";

/// The tests take turns: each says which build it is.
static TURN: Mutex<()> = Mutex::const_new(());

/// A turn as a released app (`false`) or a test build (`true`).
async fn as_built(plain_http: bool) -> MutexGuard<'static, ()> {
    let turn = TURN.lock().await;
    allow_plain_http(plain_http);
    turn
}

fn store(dir: &tempfile::TempDir) -> StoreConfig {
    StoreConfig {
        base: dir.path().to_str().unwrap().to_owned(),
        key: None,
    }
}

/// Whether `result` failed with the refusal of plain HTTP, said as the apps say it (what
/// they show is `message`): [`Error::NotSecure`], or a failure with a refused redirect deep
/// beneath it.
fn not_secure<T>(result: &Result<T, Error>) -> bool {
    match result {
        Err(e) => {
            let said = e.message();
            assert!(
                !matches!(e, Error::NotSecure) || said == NOT_SECURE,
                "said otherwise: {said}"
            );
            said == NOT_SECURE
        }
        Ok(_) => false,
    }
}

/// Whether `result` failed with the refusal of a call's SFU on plain HTTP, said as the apps
/// say it.
fn call_not_secure<T>(result: &Result<T, Error>) -> bool {
    match result {
        Err(e) => {
            let said = e.message();
            assert!(
                !matches!(e, Error::CallNotSecure) || said == CALL_NOT_SECURE,
                "said otherwise: {said}"
            );
            said == CALL_NOT_SECURE
        }
        Ok(_) => false,
    }
}

/// What the apps say beside a call of someone in it whose SFU this device may not use: who,
/// by their name in the room, and why.
fn member_not_secure(name: &str) -> String {
    format!("{name} can't be heard or seen: their call server isn't secure.")
}

/// Whether `result` failed as the SFU of `name` that this device may not use (on plain HTTP
/// elsewhere), told apart as the apps tell it ([`Error::MemberCallNotSecure`]), and said as
/// they show it.
fn refused_for<T>(result: &Result<T, Error>, name: &str) -> bool {
    match result {
        Err(e @ Error::MemberCallNotSecure(_)) => {
            assert_eq!(e.message(), member_not_secure(name));
            true
        }
        _ => false,
    }
}

/// Within a while: a server that does not answer is given up on by then. (Each call boxes
/// what it waits on: the SDK's futures are large.)
async fn soon<T>(work: impl Future<Output = T>) -> T {
    tokio::time::timeout(Duration::from_secs(60), work)
        .await
        .expect("done within a minute")
}

/// A server typed as an `http://` address elsewhere is refused before anything is asked, in
/// whatever case it is written; one on the device is not. A test build asks it.
#[tokio::test]
async fn a_typed_plain_address_is_refused_unless_it_is_on_this_device() {
    let dir = tempfile::tempdir().unwrap();
    let store = store(&dir);
    {
        let _released = as_built(false).await;
        for typed in [
            ELSEWHERE,
            "HTTP://smaltino-lab.invalid",
            " http://192.0.2.1:8008 ",
        ] {
            let login = soon(Box::pin(App::login(&store, typed, "ada", "secret", "test"))).await;
            assert!(not_secure(&login), "{typed}: {:?}", login.err());
            let oauth = soon(Box::pin(App::begin_oauth(
                &store,
                typed,
                "https://smaltino.example/back",
                "https://smaltino.example/",
                true,
            )))
            .await;
            assert!(not_secure(&oauth), "{typed}: by its page");
            assert!(
                not_secure(&soon(Box::pin(sign_in_ways(typed))).await),
                "{typed}: ways"
            );
        }
        // Nothing listens there: refused for that, not for plain HTTP.
        let here = soon(Box::pin(App::login(
            &store,
            "http://127.0.0.1:9",
            "ada",
            "s",
            "test",
        )))
        .await;
        assert!(here.is_err() && !not_secure(&here), "{:?}", here.err());
        // A name is asked over HTTPS.
        let named = soon(Box::pin(sign_in_ways("smaltino-lab.invalid"))).await;
        assert!(named.is_err() && !not_secure(&named));
    }
    let _test_build = as_built(true).await;
    let login = soon(Box::pin(App::login(
        &store, ELSEWHERE, "ada", "secret", "test",
    )))
    .await;
    assert!(login.is_err() && !not_secure(&login), "{:?}", login.err());
    assert!(!not_secure(&soon(Box::pin(sign_in_ways(ELSEWHERE))).await));
}

/// A QR code that a device signed in shows (MSC4388's, as any app writes it: its prefix, its
/// version, who shows it, a key, where the two meet), naming `base_url` as the server.
fn code_naming(base_url: &str) -> Vec<u8> {
    let rendezvous = "e8da6355-550b-4a32-a193-1619d9830668";
    [
        b"IO_ELEMENT_MSC4388".as_slice(),
        &[3, 1],
        &[7; 32],
        &[u8::try_from(rendezvous.len()).unwrap()],
        rendezvous.as_bytes(),
        &[u8::try_from(base_url.len()).unwrap()],
        base_url.as_bytes(),
    ]
    .concat()
}

/// A QR code scanned that names a server on plain HTTP elsewhere is refused before anything
/// is asked there; a test build asks it.
#[tokio::test]
async fn a_scanned_code_that_names_plain_http_elsewhere_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let store = store(&dir);
    let code = code_naming(&format!("{ELSEWHERE}/"));
    let scan = || async {
        soon(Box::pin(QrLogin::new().sign_in_scanned(
            &store,
            &code,
            "https://smaltino.example/",
            true,
            Box::new(|_| {}),
        )))
        .await
    };
    {
        let _released = as_built(false).await;
        let scanned = scan().await;
        assert!(not_secure(&scanned), "{:?}", scanned.err());
    }
    let _test_build = as_built(true).await;
    let scanned = scan().await;
    assert!(
        scanned.is_err() && !not_secure(&scanned),
        "{:?}",
        scanned.err()
    );
}

/// A server whose `.well-known` leads to plain HTTP elsewhere is refused before the server it
/// leads to is asked anything; in a test build it is asked.
#[tokio::test]
async fn a_well_known_that_leads_to_plain_http_elsewhere_is_refused() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/.well-known/matrix/client"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_json(serde_json::json!({ "m.homeserver": { "base_url": ELSEWHERE } })),
        )
        .mount(&server)
        .await;
    let dir = tempfile::tempdir().unwrap();
    let store = store(&dir);
    {
        let _released = as_built(false).await;
        let login = soon(Box::pin(App::login(
            &store,
            &server.uri(),
            "ada",
            "secret",
            "test",
        )))
        .await;
        assert!(not_secure(&login), "{:?}", login.err());
        assert!(not_secure(
            &soon(Box::pin(sign_in_ways(&server.uri()))).await
        ));
    }
    let _test_build = as_built(true).await;
    let login = soon(Box::pin(App::login(
        &store,
        &server.uri(),
        "ada",
        "secret",
        "test",
    )))
    .await;
    assert!(login.is_err() && !not_secure(&login), "{:?}", login.err());
}

/// A redirect to plain HTTP elsewhere is not followed, and said as the same refusal; one to
/// the device itself is. In a test build both are followed.
#[tokio::test]
async fn a_redirect_to_plain_http_elsewhere_is_not_followed() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/.well-known/matrix/client"))
        .respond_with(
            ResponseTemplate::new(302)
                .insert_header("location", format!("{ELSEWHERE}/.well-known/matrix/client")),
        )
        .mount(&server)
        .await;
    let near = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/.well-known/matrix/client"))
        .respond_with(ResponseTemplate::new(302).insert_header(
            "location",
            format!("{}/elsewhere/.well-known/matrix/client", near.uri()),
        ))
        .mount(&near)
        .await;
    let dir = tempfile::tempdir().unwrap();
    let store = store(&dir);
    {
        let _released = as_built(false).await;
        let login = soon(Box::pin(App::login(
            &store,
            &server.uri(),
            "ada",
            "secret",
            "test",
        )))
        .await;
        assert!(not_secure(&login), "{:?}", login.err());
        let near_login = soon(Box::pin(App::login(
            &store,
            &near.uri(),
            "ada",
            "secret",
            "test",
        )))
        .await;
        assert!(near_login.is_err() && !not_secure(&near_login));
        let asked: Vec<String> = near
            .received_requests()
            .await
            .unwrap_or_default()
            .iter()
            .map(|request| request.url.path().to_owned())
            .collect();
        assert!(
            asked.iter().any(|path| path.starts_with("/elsewhere/")),
            "the redirect on this device was not followed: {asked:?}"
        );
    }
    let _test_build = as_built(true).await;
    let login = soon(Box::pin(App::login(
        &store,
        &server.uri(),
        "ada",
        "secret",
        "test",
    )))
    .await;
    assert!(login.is_err() && !not_secure(&login), "{:?}", login.err());
}

/// A kept session whose server is on plain HTTP elsewhere is not resumed, nor signed in again
/// as its device, and what was kept of it is left as it is; one whose server is on the device
/// is resumed. A test build resumes both.
#[tokio::test]
async fn a_kept_session_on_plain_http_elsewhere_is_not_resumed_and_left_as_it_is() {
    let dir = tempfile::tempdir().unwrap();
    let kept = |homeserver: &str, name: &str| {
        let folder = dir.path().join(name);
        std::fs::create_dir(&folder).unwrap();
        // (What a store is told by: the core makes none anew where it is missing.)
        std::fs::write(folder.join(matrix_sdk::STATE_STORE_DATABASE_NAME), b"").unwrap();
        let session = Session::from_json(
            &serde_json::json!({
                "homeserver": homeserver,
                "store": folder.to_str().unwrap(),
                "user_id": "@ada:smaltino-lab.invalid",
                "device_id": "ADADEVICE",
                "access_token": "kept-token",
            })
            .to_string(),
        )
        .unwrap();
        (session, folder)
    };
    let (elsewhere, folder) = kept(&format!("{ELSEWHERE}/"), "elsewhere");
    let (here, _) = kept("http://127.0.0.1:9/", "here");
    {
        let _released = as_built(false).await;
        let restored = soon(Box::pin(App::restore(elsewhere.clone(), None))).await;
        assert!(not_secure(&restored), "{:?}", restored.err());
        let again = soon(Box::pin(App::login_again(
            elsewhere.clone(),
            None,
            "secret",
        )))
        .await;
        assert!(not_secure(&again), "{:?}", again.err());
        // Left as it was: nothing opened or written, nothing taken away.
        let left: Vec<_> = std::fs::read_dir(&folder)
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect();
        assert_eq!(left, [matrix_sdk::STATE_STORE_DATABASE_NAME]);
        let restored = soon(Box::pin(App::restore(here, None))).await;
        assert!(!not_secure(&restored), "{:?}", restored.err());
    }
    let _test_build = as_built(true).await;
    let restored = soon(Box::pin(App::restore(elsewhere, None))).await;
    assert!(!not_secure(&restored), "{:?}", restored.err());
}

/// Against the lab server: a released app signs in at it by its address on this device, and
/// refuses the same server as an address elsewhere (where the lab is not, which no request
/// reaches).
#[tokio::test(flavor = "multi_thread")]
async fn a_released_app_signs_in_at_a_server_on_this_device() {
    let Some(lab) = common::lab_url() else { return };
    let _released = as_built(false).await;
    let dir = tempfile::tempdir().unwrap();
    let store = store(&dir);
    let name = format!("https{}", common::run());
    common::register(&lab, &name, "https-secret-1").await;
    let app = soon(Box::pin(App::login(
        &store,
        &lab,
        &name,
        "https-secret-1",
        "core test",
    )))
    .await
    .expect("signed in on this device");
    assert!(app.user_id().starts_with(&format!("@{name}:")));
    let port = lab.rsplit(':').next().unwrap().trim_end_matches('/');
    let elsewhere = format!("http://smaltino-lab.invalid:{port}");
    let login = soon(Box::pin(App::login(
        &store,
        &elsewhere,
        &name,
        "https-secret-1",
        "core test",
    )))
    .await;
    assert!(not_secure(&login), "{:?}", login.err());
}

/// Where a homeserver offers its SFU for calls (MSC4143), as the proxy makes the lab server
/// offer it.
#[derive(Clone, Copy, Debug)]
enum Offered {
    /// At the route Matrix 1.20 specifies, `/_matrix/client/v1/rtc/transports`, and nowhere
    /// else.
    AtTheRoute,
    /// In its well-known (`org.matrix.msc4143.rtc_foci`), as a homeserver from before there
    /// was a route, which gives out no tokens itself either: those come from the token
    /// service an SFU there names.
    InTheWellKnown,
}

/// The lab server behind a proxy that has it offer `transports` for calls, `where` it says.
/// Before anyone signs in through it: a client keeps what the well-known said.
async fn offering(lab: &str, offered: Offered, transports: serde_json::Value) -> Proxy {
    let proxy = Proxy::start(lab);
    let unknown = |path: &str| {
        json!({
            "path": path, "action": "answer", "status": 404,
            "json": { "errcode": "M_UNRECOGNIZED", "error": "Unrecognized request" },
        })
    };
    let rules = match offered {
        Offered::AtTheRoute => vec![
            json!({
                "path": r"^/_matrix/client/v1/rtc/transports", "action": "answer",
                "json": { "transports": transports },
            }),
            unknown(r"^/_matrix/client/unstable/org\.matrix\.msc4143/rtc/transports"),
            json!({
                "path": r"^/\.well-known/matrix/client", "action": "strip",
                "member": ["org.matrix.msc4143.rtc_foci"],
            }),
        ],
        Offered::InTheWellKnown => vec![
            unknown(r"^/_matrix/client/v1/rtc/transports"),
            unknown(r"^/_matrix/client/unstable/org\.matrix\.msc4143/rtc/transports"),
            unknown(r"/rtc/livekit/get_token"),
            json!({
                "path": r"^/\.well-known/matrix/client", "action": "answer",
                "json": {
                    "m.homeserver": { "base_url": proxy.url() },
                    "org.matrix.msc4143.rtc_foci": transports,
                },
            }),
        ],
    };
    for rule in &rules {
        proxy.add(rule).await;
    }
    proxy
}

/// What a request a call makes for itself has in its path: our membership in it (in room
/// state or a sticky event, or its leave for later), a token for an SFU from the homeserver,
/// or the `OpenID` token a token service takes in exchange for one.
const CALL_REQUESTS: &str =
    r"call\.member|rtc\.member|delayed_event|/rtc/livekit/get_token|/openid/request_token";

/// `app` joins the call of `room`: the handle, and what it is told of the call from then on.
async fn join(
    app: &App,
    room: &str,
) -> (Result<CallHandle, Error>, watch::Receiver<Vec<CallUpdate>>) {
    let (on_update, heard) = common::collecting::<CallUpdate>();
    (soon(Box::pin(app.join_call(room, on_update))).await, heard)
}

/// The call is joined, as `heard` tells it.
async fn joined(heard: &mut watch::Receiver<Vec<CallUpdate>>, whose: &str) {
    common::wait_for(heard, &format!("{whose} in the call"), |all| {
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
}

/// Leaves the call, and waits until it is over.
async fn leave(call: &CallHandle, heard: &mut watch::Receiver<Vec<CallUpdate>>, whose: &str) {
    call.leave();
    common::wait_for(heard, &format!("the end of {whose} call"), |all| {
        all.iter()
            .any(|u| matches!(u, CallUpdate::Ended { .. }))
            .then_some(())
    })
    .await;
}

/// Where the homeserver offers its SFU on plain HTTP elsewhere, at the route Matrix specifies
/// or as a token service in its well-known, a released app refuses the call before joining
/// it, in plain words: no membership goes out, and no token is asked for, of the homeserver or
/// of the token service. A test build joins.
#[tokio::test(flavor = "multi_thread")]
async fn a_call_is_refused_before_it_is_joined_where_the_sfu_offered_is_on_plain_http_elsewhere() {
    let Some(lab) = common::lab_url() else { return };
    let dir = tempfile::tempdir().unwrap();
    let store = store(&dir);
    for (n, offered, transports) in [
        (
            1,
            Offered::AtTheRoute,
            json!([{ "type": "m.livekit", "url": SFU_ELSEWHERE }]),
        ),
        (
            2,
            Offered::InTheWellKnown,
            json!([{ "type": "livekit", "livekit_service_url": format!("{ELSEWHERE}/livekit/jwt") }]),
        ),
    ] {
        let proxy = offering(&lab, offered, transports).await;
        let name = format!("callplain{n}{}", common::run());
        common::register(&lab, &name, "call-secret-1").await;
        let released = as_built(false).await;
        // (Signed in as released: through the proxy, on this device.)
        let (app, _rooms, _list) =
            common::syncing(&store, proxy.url(), &name, "call-secret-1").await;
        let room = app
            .create_room(Some("Calls"), &[], false, None)
            .await
            .unwrap();
        let (call, _heard) = join(&app, &room).await;
        assert!(call_not_secure(&call), "{offered:?}: {:?}", call.err());
        let asked = proxy
            .log(&json!({ "path": CALL_REQUESTS, "token": common::token(&app) }))
            .await;
        assert!(
            asked.is_empty(),
            "{offered:?}: asked for the call: {asked:?}"
        );
        drop(released);

        let _test_build = as_built(true).await;
        let (call, mut heard) = join(&app, &room).await;
        let call = call.unwrap_or_else(|e| panic!("{offered:?}, joined in a test build: {e}"));
        joined(&mut heard, "the test build").await;
        leave(&call, &mut heard, "the test build's").await;
    }
}

/// A token service on this device, offered for calls beside an SFU on plain HTTP elsewhere:
/// a released app calls through the token service, and its membership names that alone. Where
/// the token service names an SFU on plain HTTP elsewhere, or sends the request for a token
/// there by a redirect, the app does not take it, in plain words; an SFU on this device it
/// takes. A test build takes them all.
#[tokio::test(flavor = "multi_thread")]
async fn a_call_takes_no_sfu_on_plain_http_elsewhere_from_its_token_service() {
    let Some(lab) = common::lab_url() else { return };
    let service = MockServer::start().await;
    let proxy = offering(
        &lab,
        Offered::InTheWellKnown,
        json!([
            { "type": "m.livekit", "url": SFU_ELSEWHERE },
            { "type": "livekit", "livekit_service_url": service.uri() },
        ]),
    )
    .await;
    let dir = tempfile::tempdir().unwrap();
    let store = store(&dir);
    let name = format!("callservice{}", common::run());
    common::register(&lab, &name, "call-secret-1").await;
    let _released = as_built(false).await;
    let (app, _rooms, _list) = common::syncing(&store, proxy.url(), &name, "call-secret-1").await;
    let token = common::token(&app);
    let room = app
        .create_room(Some("Calls"), &[], false, None)
        .await
        .unwrap();
    let (call, mut heard) = join(&app, &room).await;
    let call = call.expect("in the call, through the token service");
    joined(&mut heard, "the released app").await;
    let membership = proxy
        .log_settled(
            &json!({ "method": "PUT", "path": r"call\.member|rtc\.member", "token": token }),
        )
        .await;
    assert!(
        membership.iter().any(|sent| sent.status == Some(200)),
        "the membership: {membership:?}"
    );
    let service_named = service.uri().replace('.', r"\.");
    for (said, named) in [
        (service_named.as_str(), true),
        (r"smaltino-lab\.invalid", false),
    ] {
        let naming = proxy
            .log(&json!({ "method": "PUT", "path": r"call\.member|rtc\.member", "token": token, "body": said }))
            .await;
        assert_eq!(
            !naming.is_empty(),
            named,
            "the membership names {said}: {naming:?}"
        );
    }

    let answers = |sfu: &str| {
        Mock::given(method("POST"))
            .and(path("/sfu/get"))
            .respond_with(
                ResponseTemplate::new(200).set_body_json(json!({ "url": sfu, "jwt": "a.b.c" })),
            )
    };
    // An SFU elsewhere, on plain HTTP.
    answers(SFU_ELSEWHERE).mount(&service).await;
    let sfu = soon(call.own_sfu()).await;
    assert!(call_not_secure(&sfu), "{:?}", sfu.as_ref().map(|s| &s.url));
    // A redirect there.
    service.reset().await;
    Mock::given(method("POST"))
        .and(path("/sfu/get"))
        .respond_with(
            ResponseTemplate::new(307)
                .insert_header("location", format!("{ELSEWHERE}/livekit/jwt/sfu/get")),
        )
        .mount(&service)
        .await;
    let sfu = soon(call.own_sfu()).await;
    assert!(call_not_secure(&sfu), "{:?}", sfu.as_ref().map(|s| &s.url));
    // An SFU on this device.
    service.reset().await;
    answers("ws://127.0.0.1:9/livekit/sfu")
        .mount(&service)
        .await;
    let sfu = soon(call.own_sfu()).await.expect("an SFU on this device");
    assert_eq!(sfu.url, "ws://127.0.0.1:9/livekit/sfu");

    // A test build takes the one elsewhere.
    allow_plain_http(true);
    service.reset().await;
    answers(SFU_ELSEWHERE).mount(&service).await;
    let sfu = soon(call.own_sfu()).await;
    allow_plain_http(false);
    assert_eq!(
        sfu.expect("an SFU elsewhere, in a test build").url,
        SFU_ELSEWHERE
    );
    leave(&call, &mut heard, "the").await;
}

/// Someone else in the call whose membership names an SFU on plain HTTP elsewhere (a test
/// build of theirs took it): a released app asks no token for it, and hands it to no media
/// library, in plain words. A test build asks.
#[tokio::test(flavor = "multi_thread")]
async fn a_member_on_an_sfu_on_plain_http_elsewhere_is_not_reached() {
    let Some(lab) = common::lab_url() else { return };
    let service = MockServer::start().await;
    let host_proxy = offering(
        &lab,
        Offered::InTheWellKnown,
        json!([{ "type": "livekit", "livekit_service_url": service.uri() }]),
    )
    .await;
    let guest_proxy = offering(
        &lab,
        Offered::AtTheRoute,
        json!([{ "type": "m.livekit", "url": SFU_ELSEWHERE }]),
    )
    .await;
    let dir = tempfile::tempdir().unwrap();
    let store = store(&dir);
    let run = common::run();
    let (host_name, guest_name) = (format!("callhost{run}"), format!("callguest{run}"));
    common::register(&lab, &host_name, "host-secret-1").await;
    common::register(&lab, &guest_name, "guest-secret-1").await;
    let test_build = as_built(true).await;
    let (host, _host_rooms, mut host_list) =
        common::syncing(&store, host_proxy.url(), &host_name, "host-secret-1").await;
    let (guest, _guest_rooms, mut guest_list) =
        common::syncing(&store, guest_proxy.url(), &guest_name, "guest-secret-1").await;
    let room = host
        .create_room(Some("Calls"), &[guest.user_id().to_owned()], false, None)
        .await
        .unwrap();
    common::wait_for(&mut guest_list, "the invitation", |rooms| {
        common::find(rooms, &room)
            .filter(|r| r.membership == Membership::Invited)
            .map(|_| ())
    })
    .await;
    guest.join_room(&room).await.unwrap();
    common::wait_for(&mut host_list, "the guest in the room", |rooms| {
        common::find(rooms, &room)
            .filter(|r| r.member_count == 2)
            .map(|_| ())
    })
    .await;
    // The guest's test build takes the SFU elsewhere, and its membership names it.
    let (guest_call, mut guest_heard) = join(&guest, &room).await;
    let guest_call = guest_call.expect("the guest in the call, in a test build");
    joined(&mut guest_heard, "the guest").await;
    drop(test_build);

    let _released = as_built(false).await;
    let (host_call, mut host_heard) = join(&host, &room).await;
    let host_call = host_call.expect("the host in the call");
    let guests = common::wait_for(&mut host_heard, "the guest, at the host", |all| {
        all.iter().rev().find_map(|u| match u {
            CallUpdate::Members { members, .. } => members
                .iter()
                .find(|m| !m.own && m.user_id == guest.user_id())
                .map(|m| m.member_id.clone()),
            _ => None,
        })
    })
    .await;
    let theirs = soon(host_call.sfu_of(&guests)).await;
    assert!(
        refused_for(&theirs, &guest_name),
        "{:?}",
        theirs.as_ref().map(|s| s.as_ref().map(|s| &s.url))
    );
    let asked = host_proxy
        .log(&json!({
            "path": r"/rtc/livekit/get_token|/openid/request_token",
            "token": common::token(&host),
        }))
        .await;
    assert!(asked.is_empty(), "the host asked for a token: {asked:?}");
    // A test build asks (and is refused by the homeserver here, which gives out none).
    allow_plain_http(true);
    let theirs = soon(host_call.sfu_of(&guests)).await;
    allow_plain_http(false);
    assert!(!refused_for(&theirs, &guest_name), "a test build");
    leave(&host_call, &mut host_heard, "the host's").await;
    leave(&guest_call, &mut guest_heard, "the guest's").await;
}

/// The members of the call that `heard` told of last, but this device's own.
fn others(all: &[CallUpdate]) -> Option<Vec<String>> {
    all.iter().rev().find_map(|u| match u {
        CallUpdate::Members { members, .. } => Some(
            members
                .iter()
                .filter(|m| !m.own)
                .map(|m| m.member_id.clone())
                .collect(),
        ),
        _ => None,
    })
}

/// Someone in the call whose SFU a released app may not use (on plain HTTP elsewhere) is told
/// apart by what asking for their SFU fails with: who, by their name in the room, and why, in
/// plain words, which the apps show beside the call rather than leave them unheard and unseen
/// without a word. Whether their membership names that SFU, or their token service does; for
/// as long as it does: a device of theirs whose token service names an SFU on this device is
/// reached, and is again once it names one elsewhere no more. Who left the call is not asked
/// for any more, and the call goes on with the others. The guest's first device, a test build
/// of hers, takes the SFU elsewhere, and its membership names it; her second calls through the
/// host's token service (on this device), which the test has name one SFU or the other.
#[tokio::test(flavor = "multi_thread")]
#[allow(clippy::too_many_lines)] // one story, told in order
async fn a_member_on_an_sfu_that_may_not_be_used_is_said_by_name_while_on_it() {
    let Some(lab) = common::lab_url() else { return };
    let service = MockServer::start().await;
    let host_proxy = offering(
        &lab,
        Offered::InTheWellKnown,
        json!([{ "type": "livekit", "livekit_service_url": service.uri() }]),
    )
    .await;
    let plain_proxy = offering(
        &lab,
        Offered::AtTheRoute,
        json!([{ "type": "m.livekit", "url": SFU_ELSEWHERE }]),
    )
    .await;
    let (dir, second_dir) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (store, second_store) = (store(&dir), store(&second_dir));
    let run = common::run();
    let (host_name, guest_name) = (format!("callhoster{run}"), format!("callgina{run}"));
    common::register(&lab, &host_name, "host-secret-1").await;
    common::register(&lab, &guest_name, "guest-secret-1").await;
    let test_build = as_built(true).await;
    let (host, _host_rooms, mut host_list) =
        common::syncing(&store, host_proxy.url(), &host_name, "host-secret-1").await;
    let (guest, _guest_rooms, mut guest_list) =
        common::syncing(&store, plain_proxy.url(), &guest_name, "guest-secret-1").await;
    guest.set_display_name("Gina").await.unwrap();
    let room = host
        .create_room(Some("Calls"), &[guest.user_id().to_owned()], false, None)
        .await
        .unwrap();
    common::wait_for(&mut guest_list, "the invitation", |rooms| {
        common::find(rooms, &room)
            .filter(|r| r.membership == Membership::Invited)
            .map(|_| ())
    })
    .await;
    guest.join_room(&room).await.unwrap();
    common::wait_for(&mut host_list, "the guest in the room", |rooms| {
        common::find(rooms, &room)
            .filter(|r| r.member_count == 2)
            .map(|_| ())
    })
    .await;
    let (guest_call, mut guest_heard) = join(&guest, &room).await;
    let guest_call = guest_call.expect("the guest in the call, in a test build");
    joined(&mut guest_heard, "the guest").await;
    drop(test_build);

    let _released = as_built(false).await;
    let (host_call, mut host_heard) = join(&host, &room).await;
    let host_call = host_call.expect("the host in the call");
    let first = common::wait_for(&mut host_heard, "the guest, at the host", |all| {
        others(all).and_then(|ids| ids.into_iter().next())
    })
    .await;
    // Her membership names the SFU elsewhere: refused before anything is asked, by her name.
    let theirs = soon(host_call.sfu_of(&first)).await;
    assert!(refused_for(&theirs, "Gina"), "{:?}", theirs.err());

    // Her second device, through the host's token service.
    let (second, _second_rooms, mut second_list) = common::syncing(
        &second_store,
        host_proxy.url(),
        &guest_name,
        "guest-secret-1",
    )
    .await;
    common::wait_for(
        &mut second_list,
        "the room, on her second device",
        |rooms| {
            common::find(rooms, &room)
                .filter(|r| r.membership == Membership::Joined)
                .map(|_| ())
        },
    )
    .await;
    let (second_call, mut second_heard) = join(&second, &room).await;
    let second_call = second_call.expect("the guest's second device in the call");
    joined(&mut second_heard, "the guest's second device").await;
    let other = common::wait_for(&mut host_heard, "her second device, at the host", |all| {
        others(all).and_then(|ids| ids.into_iter().find(|id| *id != first))
    })
    .await;
    let answers = |sfu: &str| {
        Mock::given(method("POST"))
            .and(path("/sfu/get"))
            .respond_with(
                ResponseTemplate::new(200).set_body_json(json!({ "url": sfu, "jwt": "a.b.c" })),
            )
    };
    let here = "ws://127.0.0.1:9/livekit/sfu";
    answers(here).mount(&service).await;
    let theirs = soon(host_call.sfu_of(&other))
        .await
        .expect("her SFU on this device")
        .expect("one to get into");
    assert_eq!(theirs.url, here);
    // Its token service names an SFU elsewhere: refused, by her name; then here again.
    service.reset().await;
    answers(SFU_ELSEWHERE).mount(&service).await;
    let theirs = soon(host_call.sfu_of(&other)).await;
    assert!(refused_for(&theirs, "Gina"), "{:?}", theirs.err());
    service.reset().await;
    answers(here).mount(&service).await;
    let theirs = soon(host_call.sfu_of(&other)).await;
    assert_eq!(
        theirs.expect("reached again").map(|s| s.url).as_deref(),
        Some(here)
    );

    // Her first device leaves: gone from the call, which goes on with her second.
    leave(&guest_call, &mut guest_heard, "the guest's").await;
    common::wait_for(
        &mut host_heard,
        "her first device gone, at the host",
        |all| {
            others(all)
                .filter(|ids| *ids == [other.clone()])
                .map(|_| ())
        },
    )
    .await;
    let theirs = soon(host_call.sfu_of(&first)).await;
    assert!(
        matches!(theirs, Ok(None)),
        "asked for one who left: {:?}",
        theirs.map(|s| s.map(|s| s.url))
    );
    leave(&second_call, &mut second_heard, "the second device's").await;
    leave(&host_call, &mut host_heard, "the host's").await;
}
