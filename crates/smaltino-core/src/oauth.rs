//! Signing in the way servers with an authentication service have it (OAuth 2.0; what
//! matrix.org does). The password is never typed into this app: the user goes to the
//! server's own sign-in page, in a browser, and comes back with a code that this app
//! exchanges for its tokens.
//!
//! In three steps for the client. It asks what the server offers ([`sign_in_ways`]). It
//! begins ([`App::begin_oauth`]) and shows the address it is given in a browser, saying
//! where the browser is to come back to. When the browser has come back there, it hands
//! over the address it came back with ([`OAuthSignIn::finish`]) and is signed in.
//!
//! The tokens of such a session are short-lived and renewed as they are used. Every
//! renewal changes what must be kept to resume later, so the client is told
//! ([`App::subscribe_session`]) and keeps the new session in place of the old one; or,
//! where another process uses the session too (iOS's extension for notifications), the
//! core keeps it itself from inside the renewal, through the platform (`renewals.rs`).

use matrix_sdk::{
    Client, SessionChange,
    authentication::oauth::{
        ClientId, ClientRegistrationData, CsrfToken, OAuthSession, UserSession,
        registration::{ApplicationType, ClientMetadata, Localized, OAuthGrantType},
    },
    ruma::{
        api::client::{
            discovery::get_authorization_server_metadata::v1::{
                AuthorizationServerMetadata, Prompt,
            },
            session::get_login_types::v3::LoginType,
        },
        serde::Raw,
    },
    store::RoomLoadSettings,
    utils::UrlOrQuery,
};
use std::sync::Arc;

use serde::Serialize;
use tokio::sync::broadcast::error::RecvError;
use url::Url;

use crate::{
    App, Callback, Error, Result, Session, SessionKeeper, StoreConfig, Subscription, app,
    renewals::{self, Shared},
};

/// How one can sign in at a server.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
// (Each a way of its own, that the server has or has not.)
#[allow(clippy::struct_excessive_bools)]
pub struct SignInWays {
    /// With a name and a password, typed into this app.
    pub password: bool,
    /// At the server's own sign-in page, in a browser.
    pub browser: bool,
    /// The older way to the same end ("single sign-on"): the server sends the browser on
    /// to where its accounts are kept, and it comes back with a token to sign in with.
    pub sso: bool,
    /// An account can be made at that page: the server says it takes `prompt=create`, which a
    /// server that lets nobody make one leaves out.
    pub create: bool,
}

/// Whether the server says that people can make an account at its own page.
fn offers_signup(metadata: &AuthorizationServerMetadata) -> bool {
    metadata.prompt_values_supported.contains(&Prompt::Create)
}

/// Asks a server how one can sign in there. `homeserver` is a name or an address, as for
/// [`App::login`].
pub async fn sign_in_ways(homeserver: &str) -> Result<SignInWays> {
    // Not of a server on plain HTTP where the app takes HTTPS only (`transport.rs`).
    crate::transport::check_typed(homeserver)?;
    let builder = Client::builder().server_name_or_homeserver_url(homeserver);
    #[cfg(not(target_family = "wasm"))]
    let builder = builder.http_client(crate::http::client().map_err(Error::Tls)?);
    let client = builder.build().await?;
    crate::transport::check(&client.homeserver())?;
    let metadata = client.oauth().server_metadata().await;
    // A server that leaves sign-ins to its authentication service may not answer this at all.
    let ways = client.matrix_auth().get_login_types().await;
    let has = |wanted: fn(&LoginType) -> bool| {
        ways.as_ref()
            .is_ok_and(|ways| ways.flows.iter().any(wanted))
    };
    Ok(SignInWays {
        password: has(|way| matches!(way, LoginType::Password(_))),
        browser: metadata.is_ok(),
        sso: has(|way| matches!(way, LoginType::Sso(_))),
        create: metadata.as_ref().is_ok_and(offers_signup),
    })
}

/// What the address the browser comes back with must carry, as the name and value of a
/// part of its query, to be the answer to this sign-in and no other: the `state` of OAuth
/// 2.0's sign-in, or the word put into the address single sign-on comes back to.
const SSO_MARK: &str = "smaltino_sso";

/// A sign-in that has begun: the user is at the server's page, or about to be.
pub struct OAuthSignIn {
    client: Client,
    store: String,
    url: String,
    /// What only the answer to this sign-in carries back ([`OAuthSignIn::answers`]): the
    /// name of a part of the query, and its value.
    mark: (&'static str, String),
    /// The older way (single sign-on): the browser comes back with a token to sign in with.
    sso: bool,
    /// What a new device is called, for single sign-on.
    device_name: Option<String>,
    /// Where renewals of the session are kept for another process too (`renewals.rs`).
    keeper: Option<Arc<dyn SessionKeeper>>,
    /// The session whose device this signs in again as, after the server ended its sign-in
    /// but kept the device ([`App::begin_oauth_again`], [`App::begin_sso_again`]).
    again: Option<Session>,
}

impl App {
    /// Begins signing in at the server's own page, as a new device. `comes_back_to` is
    /// the address the browser is sent to afterwards, which the client must be able to
    /// catch: a page of its own (web), or an address only this app opens (a phone).
    /// `home` is where the app itself lives, which the server shows the user when it
    /// asks whether to let the app in; `on_a_device` says the app is installed, not a
    /// page.
    pub async fn begin_oauth(
        store: &StoreConfig,
        homeserver: &str,
        comes_back_to: &str,
        home: &str,
        on_a_device: bool,
    ) -> Result<OAuthSignIn> {
        let (client, store_name) = new_device(store, homeserver).await?;
        begin_oauth_with(
            client,
            store_name,
            comes_back_to,
            home,
            on_a_device,
            None,
            None,
        )
        .await
    }

    /// As [`App::begin_oauth`], to make an account at the server's own page (OAuth 2.0's
    /// `prompt=create`), which signs in with it at once: always as a new device, and only
    /// where the server says it lets people make one ([`SignInWays::create`]). Another server
    /// would show its page for signing in, which leads someone without an account nowhere.
    pub async fn begin_signup(
        store: &StoreConfig,
        homeserver: &str,
        comes_back_to: &str,
        home: &str,
        on_a_device: bool,
    ) -> Result<OAuthSignIn> {
        let (client, store_name) = new_device(store, homeserver).await?;
        // Asked here once more: what the form heard may be of a while ago.
        match client.oauth().server_metadata().await {
            Ok(metadata) if offers_signup(&metadata) => {}
            Err(e) if !e.is_not_supported() => return Err(crate::transport::sign_in_error(e)),
            _ => return Err(Error::NoSignUp),
        }
        begin_oauth_with(
            client,
            store_name,
            comes_back_to,
            home,
            on_a_device,
            None,
            Some(Prompt::Create),
        )
        .await
    }

    /// As [`App::begin_oauth`], to sign in again as the device that `session` describes,
    /// after the server ended its sign-in but kept the device
    /// ([`crate::SyncState::SignInAgain`]), as [`App::login_again`] does with a password:
    /// on the store of that device (with `key`, as it was made), which keeps its keys and
    /// what it holds. The server's page is asked for that device; the sign-in fails where
    /// someone else signs in there, or the server gives another device.
    pub async fn begin_oauth_again(
        session: Session,
        key: Option<&[u8]>,
        comes_back_to: &str,
        home: &str,
        on_a_device: bool,
    ) -> Result<OAuthSignIn> {
        let client = app::client_again(&session, key).await?;
        let store = session.store.clone();
        begin_oauth_with(
            client,
            store,
            comes_back_to,
            home,
            on_a_device,
            Some(session),
            None,
        )
        .await
    }

    /// Begins signing in the older way of the two that go through a browser (single
    /// sign-on): for servers that offer it and not the newer one. Shown, come back from
    /// and finished like [`App::begin_oauth`]; `device_name` is what the new device is
    /// called.
    pub async fn begin_sso(
        store: &StoreConfig,
        homeserver: &str,
        comes_back_to: &str,
        device_name: &str,
    ) -> Result<OAuthSignIn> {
        let (client, store_name) = new_device(store, homeserver).await?;
        begin_sso_with(client, store_name, comes_back_to, Some(device_name), None).await
    }

    /// As [`App::begin_sso`], to sign in again as the device that `session` describes: see
    /// [`App::begin_oauth_again`].
    pub async fn begin_sso_again(
        session: Session,
        key: Option<&[u8]>,
        comes_back_to: &str,
    ) -> Result<OAuthSignIn> {
        let client = app::client_again(&session, key).await?;
        let store = session.store.clone();
        begin_sso_with(client, store, comes_back_to, None, Some(session)).await
    }

    /// Hands every renewal of the session to `on_change`, as the JSON to keep in place of
    /// what was kept before: with it, and not with the old one, the app can be resumed.
    ///
    /// A renewal made before this was called is handed over first: resumed with an access
    /// token that ran out, the app renews it with its first request, and an app that listens
    /// a moment later never heard of that one. It went on with the refresh token that renewal
    /// had spent, and, ended before the next renewal, was signed out at its next start.
    ///
    /// Not where renewals are shared with another process ([`App::restore_shared`]): there
    /// the keeper keeps each one from inside the renewal, and nothing comes here. A renewal
    /// heard of a moment after it was made could put this process's tokens over newer ones
    /// that the other process kept meanwhile.
    pub fn subscribe_session(&self, on_change: Callback<String>) -> Subscription {
        if self.shared.is_some() {
            return Subscription::spawn(async {});
        }
        let client = self.client().clone();
        let kept = self.session().clone();
        // (Listened for first: a renewal made between the two is told of twice, not missed.)
        let mut changes = client.subscribe_to_session_changes();
        Subscription::spawn(async move {
            if let Some(now) = current(&client, &kept)
                && now.matrix.tokens != kept.matrix.tokens
            {
                on_change(now.to_json());
            }
            loop {
                match changes.recv().await {
                    Ok(SessionChange::TokensRefreshed) => {
                        if let Some(now) = current(&client, &kept) {
                            on_change(now.to_json());
                        }
                    }
                    Ok(_) | Err(RecvError::Lagged(_)) => {}
                    Err(RecvError::Closed) => break,
                }
            }
        })
    }
}

/// The client for a sign-in as a new device, with a store of its own, whose name comes with it.
async fn new_device(store: &StoreConfig, homeserver: &str) -> Result<(Client, String)> {
    let store_name = app::new_store_name(store);
    let client = app::build_client(
        homeserver,
        &store_name,
        store.key.as_deref(),
        app::Server::AsTyped,
    )
    .await?;
    Ok((client, store_name))
}

/// [`App::begin_oauth`], [`App::begin_signup`] and [`App::begin_oauth_again`], with the client
/// made for them: for a new device, or `again` as the device of that session. `prompt` is what
/// the server's page is asked to show, where not simply to sign in.
async fn begin_oauth_with(
    client: Client,
    store_name: String,
    comes_back_to: &str,
    home: &str,
    on_a_device: bool,
    again: Option<Session>,
    prompt: Option<Prompt>,
) -> Result<OAuthSignIn> {
    let comes_back_to = Url::parse(comes_back_to).map_err(|_| Error::NotAnAddress)?;
    let home = Url::parse(home).map_err(|_| Error::NotAnAddress)?;
    // What the app tells the server of itself; the server answers with an ID for it.
    let mut about = ClientMetadata::new(
        if on_a_device {
            ApplicationType::Native
        } else {
            ApplicationType::Web
        },
        vec![OAuthGrantType::AuthorizationCode {
            redirect_uris: vec![comes_back_to.clone()],
        }],
        Localized::new(home, []),
    );
    about.client_name = Some(Localized::new("Smaltino".to_owned(), []));
    let about = Raw::new(&about).map_err(|e| Error::SignIn(e.to_string()))?;
    let device = again
        .as_ref()
        .map(|session| session.matrix.meta.device_id.clone());
    let mut request = client.oauth().login(
        comes_back_to,
        device,
        Some(ClientRegistrationData::new(about)),
        None,
    );
    if let Some(prompt) = prompt {
        request = request.prompt(vec![prompt]);
    }
    let asked = request
        .build()
        .await
        .map_err(crate::transport::sign_in_error)?;
    // The page where the password is typed: not on plain HTTP where the app takes HTTPS only
    // (`transport.rs`). (The SDK takes such pages only from a server on plain HTTP itself.)
    crate::transport::check(&asked.url)?;
    Ok(OAuthSignIn {
        client,
        store: store_name,
        url: asked.url.to_string(),
        mark: ("state", asked.state.secret().clone()),
        sso: false,
        device_name: None,
        keeper: None,
        again,
    })
}

/// [`App::begin_sso`] and [`App::begin_sso_again`], with the client made for them: for a
/// new device called `device_name`, or `again` as the device of that session.
async fn begin_sso_with(
    client: Client,
    store_name: String,
    comes_back_to: &str,
    device_name: Option<&str>,
    again: Option<Session>,
) -> Result<OAuthSignIn> {
    // The server sends the browser back with a token that signs in whoever hands it
    // over, and with nothing of its own that says which sign-in it answers. So the
    // address it comes back to carries a word that only this sign-in knows: an address
    // made up by someone else (a link, another app that catches it) cannot finish a
    // sign-in into their account, nor end this one.
    let mut comes_back_to = Url::parse(comes_back_to).map_err(|_| Error::NotAnAddress)?;
    let word = CsrfToken::new_random().secret().clone();
    comes_back_to.query_pairs_mut().append_pair(SSO_MARK, &word);
    let url = client
        .matrix_auth()
        .get_sso_login_url(comes_back_to.as_str(), None)
        .await?;
    Ok(OAuthSignIn {
        client,
        store: store_name,
        url,
        mark: (SSO_MARK, word),
        sso: true,
        device_name: device_name.map(ToOwned::to_owned),
        keeper: None,
        again,
    })
}

/// The session as it is now: what was kept at sign-in, with the tokens of this moment.
fn current(client: &Client, kept: &Session) -> Option<Session> {
    let now = client.oauth().user_session()?;
    let mut session = kept.clone();
    session.matrix.tokens = now.tokens;
    Some(session)
}

impl OAuthSignIn {
    /// The address to show in a browser: the server's sign-in page, for this app.
    pub fn url(&self) -> &str {
        &self.url
    }

    /// Has the session this sign-in makes renew its tokens as one that another process
    /// uses too, kept by `keeper`, as [`App::restore_shared`] does: from the sign-in on, so
    /// that the first run of the app is no exception. (The older way, single sign-on, has
    /// no tokens to renew.)
    pub fn share_renewals(&mut self, keeper: Arc<dyn SessionKeeper>) {
        self.keeper = Some(keeper);
    }

    /// Whether `came_back_with` is the answer to this sign-in: an address the browser came
    /// back with that carries what only this sign-in knows (OAuth 2.0's `state`, or the
    /// word single sign-on's address was given). Anything else that arrives at the app's
    /// address for coming back is someone else's, or nothing: an app passes it over and
    /// goes on waiting, for it neither finishes nor ends this sign-in.
    pub fn answers(&self, came_back_with: &str) -> bool {
        let Ok(came_back) = Url::parse(came_back_with) else {
            return false;
        };
        let (name, value) = &self.mark;
        came_back
            .query_pairs()
            .any(|(said, said_value)| said == *name && said_value == value.as_str())
    }

    /// Completes the sign-in with the address the browser came back with, which must be
    /// its answer ([`OAuthSignIn::answers`]).
    pub async fn finish(self, came_back_with: &str) -> Result<App> {
        let came_back = Url::parse(came_back_with).map_err(|_| Error::NotAnAddress)?;
        if !self.answers(came_back_with) {
            return Err(Error::NotTheAnswer);
        }
        if self.sso {
            // The older way: the address carries a token, good once and for a short while.
            let token = came_back
                .query_pairs()
                .find(|(name, _)| name == "loginToken")
                .map(|(_, token)| token.into_owned())
                .ok_or_else(|| Error::SignIn(crate::words::t("the server sent no token back")))?;
            let login = self.client.matrix_auth().login_token(&token);
            let login = match (&self.again, &self.device_name) {
                (Some(again), _) => login.device_id(again.matrix.meta.device_id.as_str()),
                (None, Some(name)) => login.initial_device_display_name(name),
                (None, None) => login,
            };
            login.send().await?;
            let matrix = self
                .client
                .matrix_auth()
                .session()
                .ok_or(Error::NotSignedIn)?;
            if let Some(again) = &self.again {
                return App::signed_in_again(self.client, again, matrix, None, None).await;
            }
            let session = Session {
                homeserver: self.client.homeserver().to_string(),
                store: self.store,
                matrix,
                oauth_client: None,
                renewals: 0,
            };
            return App::with_client(self.client, session, None).await;
        }
        // (Before the sign-in is finished: the SDK takes the lock up as it finishes.)
        let shared = match self.keeper {
            Some(keeper) => Some(Shared::begin(&self.client, renewals::APP, keeper, None).await?),
            None => None,
        };
        let oauth = self.client.oauth();
        oauth
            .finish_login(UrlOrQuery::Url(came_back))
            .await
            .map_err(crate::transport::sign_in_error)?;
        let signed_in = oauth.full_session().ok_or(Error::NotSignedIn)?;
        let matrix = matrix_sdk::authentication::matrix::MatrixSession {
            meta: signed_in.user.meta,
            tokens: signed_in.user.tokens,
        };
        let app_id = signed_in.client_id.as_str().to_owned();
        if let Some(again) = &self.again {
            return App::signed_in_again(self.client, again, matrix, Some(app_id), shared).await;
        }
        let session = Session {
            homeserver: self.client.homeserver().to_string(),
            store: self.store,
            matrix,
            oauth_client: Some(app_id),
            renewals: 0,
        };
        App::shared_with_client(self.client, session, shared).await
    }
}

impl App {
    /// [`App::with_client`], for a session just signed in, whose renewals are shared where
    /// `shared` says so.
    pub(crate) async fn shared_with_client(
        client: Client,
        session: Session,
        shared: Option<Arc<Shared>>,
    ) -> Result<App> {
        if let Some(shared) = &shared {
            shared.signed_in(&session);
        }
        App::with_client(client, session, shared).await
    }
}

/// Brings back a session that was signed in at the server's page, with the rooms that
/// `rooms` says loaded from the store: all of them for the app, one for the process that
/// is woken for a single message (`woken.rs`).
pub(crate) async fn restore(
    client: &Client,
    session: &Session,
    app_id: &str,
    rooms: RoomLoadSettings,
) -> Result<()> {
    let user = UserSession {
        meta: session.matrix.meta.clone(),
        tokens: session.matrix.tokens.clone(),
    };
    client
        .oauth()
        .restore_session(
            OAuthSession {
                client_id: ClientId::new(app_id.to_owned()),
                user,
            },
            rooms,
        )
        .await?;
    Ok(())
}
