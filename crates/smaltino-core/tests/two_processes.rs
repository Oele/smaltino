//! Two processes at one store: on iOS the extension that is woken for a notification opens the
//! key store of an app that sleeps. Having the store back, the app reads its keys anew (the SDK
//! makes its `OlmMachine` again), also while it asks the server for somebody's keys. In the SDK
//! as published the two then waited for one another for good, and nothing was sent or read any
//! more until the app was ended; our copy lets the answer through (vendor/README.md). With a
//! homeserver of the test's, and the other process in this one, under a name of its own.

use std::{path::Path, time::Duration};

use matrix_sdk::{
    Client, SessionMeta, SessionTokens,
    authentication::matrix::MatrixSession,
    cross_process_lock::CrossProcessLockConfig,
    ruma::{api::MatrixVersion, owned_user_id, user_id},
};
use serde_json::{Value, json};
use wiremock::{
    Mock, MockServer, ResponseTemplate,
    matchers::{method, path_regex},
};

const QUERY: &str = "/keys/query$";

/// How long the server takes to say whose keys are what.
const SLOW: Duration = Duration::from_millis(600);

async fn answers(server: &MockServer, path: &str, body: Value, after: Duration) {
    Mock::given(method("POST"))
        .and(path_regex(path))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_json(body)
                .set_delay(after),
        )
        .mount(server)
        .await;
}

/// The account's client on `store`, as the process called `name`.
async fn process(server: &MockServer, store: &Path, name: &str) -> Client {
    let client = Client::builder()
        .homeserver_url(server.uri())
        .server_versions([MatrixVersion::V1_11])
        .sqlite_store(store, None)
        .cross_process_store_config(CrossProcessLockConfig::multi_process(name))
        .build()
        .await
        .unwrap();
    client
        .restore_session(MatrixSession {
            meta: SessionMeta {
                user_id: owned_user_id!("@me:example.org"),
                device_id: "MINE".into(),
            },
            tokens: SessionTokens {
                access_token: "fixture".into(),
                refresh_token: None,
            },
        })
        .await
        .unwrap();
    let encryption = client.encryption();
    encryption.wait_for_e2ee_initialization_tasks().await;
    encryption
        .enable_cross_process_store_lock(name.to_owned())
        .await
        .unwrap();
    client
}

/// Takes the key store for a moment.
async fn had_the_store(client: &Client) {
    let guard = client.encryption().spin_lock_store(Some(1000)).await;
    assert!(guard.unwrap().is_some(), "the key store is not to be had");
}

#[tokio::test(flavor = "multi_thread")]
async fn the_keys_are_read_anew_while_somebodys_are_asked_for() {
    let server = MockServer::builder().start().await;
    let nothing = Duration::ZERO;
    let counts = json!({ "one_time_key_counts": { "signed_curve25519": 50 } });
    answers(&server, "/keys/upload$", counts, nothing).await;
    answers(&server, QUERY, json!({ "device_keys": {} }), SLOW).await;
    let store = tempfile::tempdir().unwrap();
    let app = process(&server, store.path(), "app").await;
    had_the_store(&app).await;
    had_the_store(&process(&server, store.path(), "extension").await).await;

    let queries = async || {
        let requests = server.received_requests().await.unwrap();
        requests
            .iter()
            .filter(|r| r.url.path().ends_with("/keys/query"))
            .count()
    };
    let before = queries().await;
    let asking = tokio::spawn({
        let encryption = app.encryption();
        async move {
            encryption
                .request_user_identity(user_id!("@peer:example.org"))
                .await
                .is_ok()
        }
    });
    while queries().await == before {
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    let both = async {
        had_the_store(&app).await;
        assert!(asking.await.unwrap(), "nobody's keys were asked for");
        app.encryption().cross_signing_status().await
    };
    tokio::time::timeout(Duration::from_secs(20), both)
        .await
        .expect("asking for keys and reading one's own anew wait for one another");
}
