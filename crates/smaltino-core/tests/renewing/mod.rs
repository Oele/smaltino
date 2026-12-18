//! Renewals of a session's tokens around answers that come late, for the test programs whose
//! lab servers sign in at their own page (OAuth 2.0): `qr.rs`, against the OAuth lab (an
//! asaroton with its own authentication server), with a device signed in at its page and one
//! signed in by QR code; and `mas.rs`, against the Synapse that leaves sign-ins to MAS. The
//! app reaches the homeserver through the lab proxy (`common::Proxy`), which answers what a
//! test has it answer; the authentication server, where the tokens are renewed, it reaches
//! without it.
//!
//! A renewal ends the access token before it (the OAuth lab does once the new one is used).
//! So a request that set out with the old token and is answered after the renewal comes back
//! refused, `M_UNKNOWN_TOKEN`, as a token that ran out does. The app must not renew for it:
//! that would spend the refresh token the renewal gave for nothing, or, renewing with the one
//! before, one that is spent, which the server refuses; and a refused renewal signs the user
//! out, the device's store deleted with it. It sends the request again, with the new token.
//! And requests that are refused at the same moment, as when the token runs out under a busy
//! app, make one renewal between them. The SDK does both for its own requests since 0.21.0
//! (#7576); the core's requests that go past it, the same (`renewals::renewed_since`).
//!
//! The renewals are counted as the app is told of them (`SessionChange::TokensRefreshed`, by
//! which the apps keep the session); and the tokens the app holds after a renewal must be
//! what it holds at the end, so that no renewal goes unseen.

#![allow(dead_code)]

use std::{
    sync::{Arc, Mutex, PoisonError},
    time::Duration,
};

use matrix_sdk::{SessionChange, SessionTokens};
use serde_json::json;
use smaltino_core::{
    App, RoomListHandle, RoomSummary, SearchFilter, StoreConfig, Subscription, SyncState,
};
use tokio::sync::{broadcast::error::RecvError, watch};

use crate::common::{self, Proxy, TIMEOUT};

/// Signs `name` in at the page of the server at `homeserver` (the proxy in front of it), as
/// a browser would, and returns the app, not syncing yet.
pub async fn signed_in_at_the_page(
    store: &StoreConfig,
    homeserver: &str,
    name: &str,
    password: &str,
) -> App {
    let asked = App::begin_oauth(
        store,
        homeserver,
        "https://smaltino.example/back",
        "https://smaltino.example/",
        false,
    )
    .await
    .unwrap();
    let came_back = common::sign_in_at_the_page(asked.url(), name, password).await;
    let app = asked.finish(&came_back).await.unwrap();
    assert!(
        app.session().oauth_client.is_some(),
        "signed in at the page"
    );
    assert!(
        app.session().matrix.tokens.refresh_token.is_some(),
        "a refresh token"
    );
    app
}

/// A request the app sends, and how.
#[derive(Clone, Copy, Debug)]
pub enum Way {
    /// A search of the server's directory of people: a request of the SDK's.
    ThroughTheSdk,
    /// A search of a room by the server, since a moment (the extension's filter): a request
    /// the core sends itself, past the SDK (`search.rs`). Only where the server takes the
    /// extension (asaroton).
    PastTheSdk,
}

impl Way {
    /// The request's path, as a proxy rule's `path`.
    fn path(self) -> &'static str {
        match self {
            Way::ThroughTheSdk => "/user_directory/search",
            Way::PastTheSdk => "/client/v3/search",
        }
    }
}

/// What a request that searches for `word` says, as a proxy rule's `body`.
fn term(word: &str) -> String {
    format!(r#""search_term":"{word}""#)
}

/// What a server answers for an access token it ended (the OAuth lab's words).
fn ended() -> serde_json::Value {
    json!({
        "errcode": "M_UNKNOWN_TOKEN",
        "error": "This session token is no longer valid.",
        "soft_logout": false,
    })
}

/// What a server answers for an access token that ran out.
fn ran_out() -> serde_json::Value {
    json!({
        "errcode": "M_UNKNOWN_TOKEN",
        "error": "Access token has expired",
        "soft_logout": true,
    })
}

/// What the app was told of its session, counted.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Told {
    /// Renewals of its tokens.
    pub renewed: usize,
    /// Refusals that no renewal mended: the session ended, as far as the app knows.
    pub refused: usize,
    /// What came faster than it was counted, and could not be.
    pub missed: u64,
}

/// An app signed in at a server's page, syncing through `proxy`, with a room of its own that
/// the server can search, and what it is told of its session counted.
pub struct Renewing<'a> {
    pub app: &'a App,
    proxy: &'a Proxy,
    room: String,
    told: Arc<Mutex<Told>>,
    states: watch::Receiver<Vec<SyncState>>,
    counting: tokio::task::JoinHandle<()>,
    _keep: (Subscription, RoomListHandle),
}

impl Drop for Renewing<'_> {
    fn drop(&mut self) {
        self.counting.abort();
    }
}

impl<'a> Renewing<'a> {
    pub async fn new(app: &'a App, proxy: &'a Proxy) -> Self {
        let told = Arc::new(Mutex::new(Told::default()));
        let mut changes = app.client().subscribe_to_session_changes();
        let counted = told.clone();
        let counting = tokio::spawn(async move {
            loop {
                let change = changes.recv().await;
                let mut told = counted.lock().unwrap_or_else(PoisonError::into_inner);
                match change {
                    Ok(SessionChange::TokensRefreshed) => told.renewed += 1,
                    Ok(SessionChange::UnknownToken(_)) => told.refused += 1,
                    Err(RecvError::Lagged(missed)) => told.missed += missed,
                    Err(RecvError::Closed) => break,
                }
            }
        });
        let (on_state, states) = common::collecting::<SyncState>();
        let state_sub = app.subscribe_sync_state(on_state);
        let (on_rooms, mut rooms) = common::channel::<Vec<RoomSummary>>();
        let rooms_sub = app.subscribe_rooms(Box::new(move |list| on_rooms(list.rooms)));
        app.start_sync().await;
        let room = app
            .create_room(Some("Kiln log"), &[], false, None)
            .await
            .unwrap();
        common::wait_for(&mut rooms, "the room, unencrypted", |rooms| {
            common::find(rooms, &room)
                .filter(|r| !r.is_encrypted)
                .map(|_| ())
        })
        .await;
        Self {
            app,
            proxy,
            room,
            told,
            states,
            counting,
            _keep: (state_sub, rooms_sub),
        }
    }

    /// The three below, with the ways of asking that the server takes: `past_the_sdk` where
    /// it takes the extension's filters for a search.
    pub async fn all_of_it(&self, past_the_sdk: bool) {
        self.refused_after_a_renewal(Way::ThroughTheSdk, "ember")
            .await;
        if past_the_sdk {
            self.refused_after_a_renewal(Way::PastTheSdk, "cinder")
                .await;
        }
        let mut ways = vec![Way::ThroughTheSdk, Way::ThroughTheSdk];
        if past_the_sdk {
            ways.push(Way::PastTheSdk);
        }
        self.refused_at_once(&ways, "flue").await;
    }

    /// A request that set out with the token before a renewal, and is answered after it:
    /// refused, as a server refuses a token it ended. It goes again with the new token, and
    /// the app does not renew a second time, nor take itself for signed out.
    pub async fn refused_after_a_renewal(&self, way: Way, word: &str) {
        let what = format!("{way:?}, refused after a renewal");
        let old = self.fresh().await;
        let told = self.told();
        let late = self
            .proxy
            .add(&json!({
                "action": "answer", "wait": true, "status": 401, "json": ended(),
                "token": old.access_token, "path": way.path(), "body": term(word), "times": 1,
            }))
            .await;
        let asked = self.ask(way, word);
        let meanwhile = async {
            self.held(&old, Some(way.path()), word, 1, &what).await;
            // Another request is refused as one whose token ran out, and the app renews.
            let renewing = "kindling";
            self.proxy
                .add(&json!({
                    "action": "answer", "status": 401, "json": ran_out(),
                    "token": old.access_token, "path": Way::ThroughTheSdk.path(),
                    "body": term(renewing), "times": 1,
                }))
                .await;
            self.ask(Way::ThroughTheSdk, renewing)
                .await
                .unwrap_or_else(|e| panic!("{what}: the request that renewed: {e}"));
            let new = self.tokens();
            assert!(new.access_token != old.access_token, "{what}: not renewed");
            self.renewed(told.renewed + 1, &what).await;
            // Only now the answer to the request that set out before it.
            self.proxy.release(late).await;
            new
        };
        let (answer, new) = tokio::join!(asked, meanwhile);
        answer.unwrap_or_else(|e| panic!("{what}: {e}"));
        self.settled(&new, told.renewed + 1, &what).await;
        self.went_again(&new, Some(way.path()), word, 1, &what)
            .await;
    }

    /// Requests that are refused at the same moment, as when the token runs out under a busy
    /// app: one renewal between them, and each goes again with the new token.
    pub async fn refused_at_once(&self, ways: &[Way], word: &str) {
        let what = format!("{ways:?}, refused at once");
        let old = self.fresh().await;
        let told = self.told();
        let at_once = self
            .proxy
            .add(&json!({
                "action": "answer", "wait": true, "status": 401, "json": ran_out(),
                "token": old.access_token, "body": term(word), "times": ways.len(),
            }))
            .await;
        let asked = futures_util::future::join_all(ways.iter().map(|way| self.ask(*way, word)));
        let meanwhile = async {
            self.held(&old, None, word, ways.len(), &what).await;
            self.proxy.release(at_once).await;
        };
        let (answers, ()) = tokio::join!(asked, meanwhile);
        for answer in answers {
            answer.unwrap_or_else(|e| panic!("{what}: {e}"));
        }
        let new = self.tokens();
        assert!(new.access_token != old.access_token, "{what}: not renewed");
        self.settled(&new, told.renewed + 1, &what).await;
        self.went_again(&new, None, word, ways.len(), &what).await;
    }

    /// Asks the server for `word`, the `way` given.
    async fn ask(&self, way: Way, word: &str) -> Result<(), String> {
        match way {
            Way::ThroughTheSdk => self.app.search_people(word, 5).await.map(drop),
            Way::PastTheSdk => {
                let since = SearchFilter {
                    after: Some(0),
                    ..SearchFilter::default()
                };
                self.app
                    .search_room(&self.room, word, &since, None)
                    .await
                    .map(|found| assert!(found.on_server, "searched by the server"))
            }
        }
        .map_err(|e| format!("{e:?}: {}", e.message()))
    }

    /// The tokens the app holds.
    fn tokens(&self) -> SessionTokens {
        self.app.client().session_tokens().expect("signed in")
    }

    fn told(&self) -> Told {
        *self.told.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Waits until the app was told of `renewed` renewals in all.
    async fn renewed(&self, renewed: usize, what: &str) {
        let deadline = tokio::time::Instant::now() + TIMEOUT;
        while self.told().renewed < renewed {
            assert!(
                tokio::time::Instant::now() < deadline,
                "{what}: told of {:?}, waiting for {renewed} renewals",
                self.told()
            );
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    }

    /// The tokens, renewed just now: the MAS lab's last a minute, and one that ran out in
    /// the middle of a test would be renewed for that, beside what the test does.
    async fn fresh(&self) -> SessionTokens {
        let renewed = self.told().renewed;
        self.app
            .client()
            .oauth()
            .refresh_access_token()
            .await
            .expect("a renewal");
        self.renewed(renewed + 1, "a renewal to begin with").await;
        self.tokens()
    }

    /// Waits until `count` requests for `word` (at `path`, where given) with `tokens` are
    /// kept waiting at the proxy.
    async fn held(
        &self,
        tokens: &SessionTokens,
        path: Option<&str>,
        word: &str,
        count: usize,
        what: &str,
    ) {
        let mut query = json!({ "token": tokens.access_token, "body": term(word) });
        if let Some(path) = path {
            query["path"] = path.into();
        }
        self.proxy
            .wait_for(&format!("{what}: {count} on the way"), &query, |passed| {
                (passed.iter().filter(|p| p.state == "held").count() == count).then_some(())
            })
            .await;
    }

    /// The requests for `word` (at `path`, where given) went again with `tokens`, `count` of
    /// them, once each, and the server answered them.
    async fn went_again(
        &self,
        tokens: &SessionTokens,
        path: Option<&str>,
        word: &str,
        count: usize,
        what: &str,
    ) {
        let mut query = json!({ "token": tokens.access_token, "body": term(word) });
        if let Some(path) = path {
            query["path"] = path.into();
        }
        let again = self.proxy.log(&query).await;
        assert!(
            again.len() == count && again.iter().all(|p| p.upstream == Some(200)),
            "{what}: sent again with the new token, {count} expected: {again:#?}"
        );
    }

    /// After a moment for what is still on its way: the app holds `tokens`, renewed
    /// `renewed` times in all; it was never told that its session ended, nor took itself for
    /// signed out; the server takes the tokens, and the app goes on.
    async fn settled(&self, tokens: &SessionTokens, renewed: usize, what: &str) {
        tokio::time::sleep(Duration::from_secs(2)).await;
        assert_eq!(
            self.told(),
            Told {
                renewed,
                refused: 0,
                missed: 0
            },
            "{what}: what the app was told of its session"
        );
        assert!(self.tokens() == *tokens, "{what}: renewed once more");
        {
            let states = self.states.borrow();
            assert!(
                !states.iter().any(|state| matches!(
                    state,
                    SyncState::SignedOut | SyncState::SignInAgain | SyncState::Error { .. }
                )),
                "{what}: the app's sync states: {states:?}"
            );
        }
        let accepted = reqwest::Client::new()
            .get(format!(
                "{}/_matrix/client/v3/account/whoami",
                self.proxy.url()
            ))
            .bearer_auth(&tokens.access_token)
            .send()
            .await
            .unwrap()
            .status();
        assert!(
            accepted.is_success(),
            "{what}: the server took the new token: {accepted}"
        );
        self.ask(Way::ThroughTheSdk, "afterwards")
            .await
            .unwrap_or_else(|e| panic!("{what}: a request afterwards: {e}"));
        assert!(self.tokens() == *tokens, "{what}: renewed afterwards");
    }
}
