//! A released app takes servers over HTTPS only, but for one on the device itself; a
//! development or test build takes plain HTTP too (`transport.rs` in the core). Each way a
//! server's address comes in: typed, found through `.well-known`, reached by a redirect, and
//! kept from an earlier sign-in. A test program of its own: whether plain HTTP is allowed is
//! the process's, and these tests change it, one at a time.

use std::time::Duration;

use smaltino_core::{App, Error, QrLogin, Session, StoreConfig, allow_plain_http, sign_in_ways};
use tokio::sync::{Mutex, MutexGuard};
use wiremock::{
    Mock, MockServer, ResponseTemplate,
    matchers::{method, path},
};

mod common;

/// What the app says of a refused server, in every app (and here, without a table, in
/// English).
const NOT_SECURE: &str = "This server doesn't use a secure connection";

/// A server elsewhere than on the device, on plain HTTP: under a name that never resolves
/// (RFC 2606), so that nothing could have been asked of it either way.
const ELSEWHERE: &str = "http://smaltino-lab.invalid:8008";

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
