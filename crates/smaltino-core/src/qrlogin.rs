//! Signing in with a QR code: a new device and one that is signed in already find each other
//! through the homeserver (a rendezvous), one showing a code and the other scanning it; each
//! confirms the other with two digits (the check code); the server's OAuth 2.0 side lets the
//! new device in once the user approves that on the device that is signed in (the device
//! authorization grant); and that device hands its keys and secrets over, so the new one is
//! verified at once.
//!
//! Two versions of it are about: MSC4388, which newer apps show and servers offer, and
//! MSC4108 (its 2024 revision), which came first. A code shown here is MSC4388's where the
//! server offers that, and MSC4108's otherwise (the SDK asks the server: matrix-sdk's
//! `unstable-msc4388`); a code scanned may be either, from this app or another.
//!
//! Only servers that sign in through OAuth 2.0 have it (matrix.org; asaroton with `[oauth]`).
//!
//! Either device may show the code. The new one, showing it, signs in at a server the user
//! names; scanning one, it signs in at the server the code names. The one signed in already
//! must have its keys backed up with a recovery key, as there is nothing else to hand over.

use std::{
    pin::pin,
    sync::{Arc, Mutex},
};

use futures_util::{
    StreamExt,
    future::{Either, select},
};
use matrix_sdk::{
    authentication::oauth::{
        ClientRegistrationData,
        qrcode::{
            CheckCodeSender, ContinuationMessageSender, GeneratedQrProgress, GrantLoginProgress,
            LoginProgress, Msc4108IntentData, QrCodeData, QrCodeIntent, QrCodeIntentData,
            QrProgress,
        },
        registration::{ApplicationType, ClientMetadata, Localized, OAuthGrantType},
    },
    ruma::{
        api::client::discovery::get_authorization_server_metadata::v1::AuthorizationServerMetadata,
        serde::Raw,
    },
};
use serde::Serialize;
use url::Url;

use crate::{
    App, Callback, Error, Result, Session, SessionKeeper, StoreConfig,
    app::{self, Server},
    renewals::{self, Shared},
    verification::CodeFor,
};

/// What a QR sign-in asks of the user next, on the device that is told it.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "step", rename_all = "snake_case")]
pub enum QrStep {
    /// Show this as a QR code, for the other device to scan: its bytes, as the code holds
    /// them (byte mode).
    ShowCode {
        code: Vec<u8>,
    },
    /// The other device has scanned the code: type in the two digits it shows.
    TypeCheckCode,
    /// Type these two digits in on the other device.
    TellCheckCode {
        digits: String,
    },
    /// On the device signed in already: approve the new device's sign-in at this page of
    /// the server, then say so (`QrLogin::approval_opened`).
    Approve {
        url: String,
    },
    /// On the new device: the other device is to approve it, at the server's page, which
    /// shows this code: the user checks there that it is this device being let in.
    AwaitingApproval {
        code: String,
    },
    /// Keys and secrets are being handed over.
    HandingOver,
    Done,
}

/// One QR sign-in, from either side: what it waits for from the user.
#[derive(Default)]
pub struct QrLogin {
    check_code: Mutex<Option<CheckCodeSender>>,
    approval: Mutex<Option<ContinuationMessageSender>>,
    /// Where the new device asked for approval, where that was not a page of the server
    /// (`of_the_server`): the sign-in was given up for it.
    elsewhere: Mutex<Option<String>>,
    /// Where renewals of the new device's session are kept for another process too
    /// (`renewals.rs`).
    keeper: Mutex<Option<Arc<dyn SessionKeeper>>>,
}

/// The two digits of a check code as they are shown.
fn digits(code: u8) -> String {
    format!("{code:02}")
}

impl QrLogin {
    pub fn new() -> Self {
        Self::default()
    }

    /// Has the session of the new device that this signs in renew its tokens as one that
    /// another process uses too, kept by `keeper`, as `App::restore_shared` does: from the
    /// sign-in on. For the new device's side; asked before it signs in.
    pub fn share_renewals(&self, keeper: Arc<dyn SessionKeeper>) {
        *self
            .keeper
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(keeper);
    }

    /// Renewals shared for the new device's `client`, where that was asked for: before it
    /// signs in, as the SDK takes the lock up when the sign-in is done.
    async fn shared(&self, client: &matrix_sdk::Client) -> Result<Option<Arc<Shared>>> {
        let keeper = self
            .keeper
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone();
        match keeper {
            Some(keeper) => Ok(Some(
                Shared::begin(client, renewals::APP, keeper, None).await?,
            )),
            None => Ok(None),
        }
    }

    /// The two digits the other device shows, typed in here.
    pub async fn enter_check_code(&self, typed: &str) -> Result<()> {
        let code: u8 = typed.trim().parse().map_err(|_| Error::CheckCodeForm)?;
        let sender = self
            .check_code
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .take()
            .ok_or(Error::NotAskedForCheckCode)?;
        sender
            .send(code)
            .await
            .map_err(|e| Error::SignIn(e.to_string()))
    }

    /// The page to approve the new device at has been opened (on the device signed in).
    pub async fn approval_opened(&self) -> Result<()> {
        let sender = self.approval_sender()?;
        sender
            .confirm()
            .await
            .map_err(|e| Error::SignIn(e.to_string()))
    }

    /// Gives up, where the other device can still be told so.
    pub async fn cancel(&self) {
        if let Ok(sender) = self.approval_sender() {
            let _ = sender.cancel().await;
        }
    }

    fn approval_sender(&self) -> Result<ContinuationMessageSender> {
        self.approval
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .take()
            .ok_or(Error::NotAskedForApproval)
    }

    fn generated(&self, progress: GeneratedQrProgress, on_step: &Callback<QrStep>) {
        match progress {
            GeneratedQrProgress::QrReady(code) => on_step(QrStep::ShowCode {
                code: code.to_bytes(),
            }),
            GeneratedQrProgress::QrScanned(sender) => {
                *self
                    .check_code
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(sender);
                on_step(QrStep::TypeCheckCode);
            }
        }
    }

    /// As a new device that shows a code, for a device signed in already to scan: signs
    /// in at `homeserver`. `home` and `on_a_device` say what the app is, to the server.
    pub async fn sign_in_showing(
        &self,
        store: &StoreConfig,
        homeserver: &str,
        home: &str,
        on_a_device: bool,
        on_step: Callback<QrStep>,
    ) -> Result<App> {
        let store_name = app::new_store_name(store);
        let client = app::build_client(
            homeserver,
            &store_name,
            store.key.as_deref(),
            Server::AsTyped,
        )
        .await?;
        let about = registration(home, on_a_device)?;
        let shared = self.shared(&client).await?;
        let oauth = client.oauth();
        let login = oauth.login_with_qr_code(Some(&about)).generate();
        let mut progress = login.subscribe_to_progress();
        let told = async {
            while let Some(now) = progress.next().await {
                match now {
                    LoginProgress::EstablishingSecureChannel(generated) => {
                        self.generated(generated, &on_step);
                    }
                    LoginProgress::WaitingForToken { user_code } => {
                        on_step(QrStep::AwaitingApproval { code: user_code });
                    }
                    LoginProgress::SyncingSecrets => on_step(QrStep::HandingOver),
                    // (Said by the flow itself once its work is done.)
                    LoginProgress::Starting | LoginProgress::Done => {}
                }
            }
        };
        let done = until_done(login.into_future(), told).await;
        done.map_err(crate::transport::sign_in_error)?;
        let app = signed_in(client, store_name, shared).await?;
        on_step(QrStep::Done);
        Ok(app)
    }

    /// As a new device that has scanned a code shown by a device signed in already: signs
    /// in at the server the code names.
    pub async fn sign_in_scanned(
        &self,
        store: &StoreConfig,
        code: &[u8],
        home: &str,
        on_a_device: bool,
        on_step: Callback<QrStep>,
    ) -> Result<App> {
        let code = read(code)?;
        let homeserver = homeserver_of(&code).ok_or(Error::NotASignInCode)?;
        let store_name = app::new_store_name(store);
        let client = app::build_client(
            &homeserver,
            &store_name,
            store.key.as_deref(),
            Server::AsTyped,
        )
        .await?;
        let about = registration(home, on_a_device)?;
        let shared = self.shared(&client).await?;
        let oauth = client.oauth();
        let login = oauth.login_with_qr_code(Some(&about)).scan(&code);
        let mut progress = login.subscribe_to_progress();
        let told = async {
            while let Some(now) = progress.next().await {
                match now {
                    LoginProgress::EstablishingSecureChannel(QrProgress { check_code }) => {
                        on_step(QrStep::TellCheckCode {
                            digits: digits(check_code),
                        });
                    }
                    LoginProgress::WaitingForToken { user_code } => {
                        on_step(QrStep::AwaitingApproval { code: user_code });
                    }
                    LoginProgress::SyncingSecrets => on_step(QrStep::HandingOver),
                    // (Said by the flow itself once its work is done.)
                    LoginProgress::Starting | LoginProgress::Done => {}
                }
            }
        };
        let done = until_done(login.into_future(), told).await;
        done.map_err(crate::transport::sign_in_error)?;
        let app = signed_in(client, store_name, shared).await?;
        on_step(QrStep::Done);
        Ok(app)
    }

    /// Tells of a step of letting a new device in; what it returns is to be cancelled: a
    /// page to approve at that is not of `server`.
    fn granting<Q>(
        &self,
        now: GrantLoginProgress<Q>,
        server: &AuthorizationServerMetadata,
        on_step: &Callback<QrStep>,
        shown: impl Fn(Q),
    ) -> Option<ContinuationMessageSender> {
        match now {
            GrantLoginProgress::EstablishingSecureChannel(q) => shown(q),
            GrantLoginProgress::WaitingForAuth {
                verification_uri,
                continuation_sender,
            } if !of_the_server(&verification_uri, server) => {
                *self
                    .elsewhere
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner) =
                    Some(verification_uri.origin().ascii_serialization());
                return Some(continuation_sender);
            }
            GrantLoginProgress::WaitingForAuth {
                verification_uri,
                continuation_sender,
            } => {
                *self
                    .approval
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(continuation_sender);
                on_step(QrStep::Approve {
                    url: verification_uri.to_string(),
                });
            }
            GrantLoginProgress::SyncingSecrets => on_step(QrStep::HandingOver),
            // (Said by the flow itself once its work is done.)
            GrantLoginProgress::Starting | GrantLoginProgress::Done => {}
        }
        None
    }

    /// What letting a new device in came to: where it failed because the new device asked
    /// for approval elsewhere than at the server, that.
    fn granted(&self, done: std::result::Result<(), impl std::fmt::Display>) -> Result<()> {
        let elsewhere = self
            .elsewhere
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .take();
        match (done, elsewhere) {
            (Ok(()), _) => Ok(()),
            (Err(_), Some(page)) => Err(Error::SignIn(crate::words::t_with(
                "the new device asked for approval at {page}, which is not your server's",
                &[("page", &page)],
            ))),
            (Err(e), None) => Err(Error::SignIn(e.to_string())),
        }
    }
}

/// What a scanned code says, if it is one to sign in with.
fn read(code: &[u8]) -> Result<QrCodeData> {
    if CodeFor::of(code) == CodeFor::Verifying {
        return Err(Error::AVerificationCode);
    }
    QrCodeData::from_bytes(code).map_err(|_| Error::NotASignInCode)
}

/// Where a new device that scanned `code` signs in: at the server the code names, if it is
/// one that a device signed in shows. MSC4108's names the server; MSC4388's the base URL of
/// the homeserver where the two meet, which is the signed-in device's own (where that device
/// says otherwise once they have met, the SDK goes there instead).
fn homeserver_of(code: &QrCodeData) -> Option<String> {
    match code.intent_data() {
        QrCodeIntentData::Msc4108 {
            data: Msc4108IntentData::Reciprocate { server_name },
            ..
        } => Some(server_name.clone()),
        QrCodeIntentData::Msc4388 { base_url, .. }
            if code.intent() == QrCodeIntent::Reciprocate =>
        {
            Some(base_url.as_url().to_string())
        }
        _ => None,
    }
}

/// Whether `page` is one of the server's: on the origin of its issuer or of one of its
/// endpoints. Where the user approves a new device is said by that device (MSC4108 and
/// MSC4388 alike), and the SDK takes any address; one whose code the user was talked into
/// scanning could send them to a page of its own, dressed as their server's, that asks for
/// their password.
fn of_the_server(page: &Url, server: &AuthorizationServerMetadata) -> bool {
    [
        Some(&server.issuer),
        Some(&server.authorization_endpoint),
        server.device_authorization_endpoint.as_ref(),
        server.account_management_uri.as_ref(),
    ]
    .into_iter()
    .flatten()
    .any(|own| own.origin() == page.origin())
}

impl App {
    /// As the device signed in already, showing a code for a new device to scan: lets it
    /// in once the user approves, and hands it the keys and secrets.
    pub async fn grant_showing(&self, login: &QrLogin, on_step: Callback<QrStep>) -> Result<()> {
        let oauth = self.client.oauth();
        let server = server_of(&oauth).await?;
        let grant = oauth.grant_login_with_qr_code().generate();
        let mut progress = grant.subscribe_to_progress();
        let told = async {
            while let Some(now) = progress.next().await {
                let elsewhere = login.granting(now, &server, &on_step, |generated| {
                    login.generated(generated, &on_step);
                });
                if let Some(sender) = elsewhere {
                    let _ = sender.cancel().await;
                }
            }
        };
        login.granted(until_done(grant.into_future(), told).await)?;
        on_step(QrStep::Done);
        Ok(())
    }

    /// As the device signed in already, having scanned the code a new device shows: lets
    /// it in once the user approves, and hands it the keys and secrets.
    pub async fn grant_scanned(
        &self,
        login: &QrLogin,
        code: &[u8],
        on_step: Callback<QrStep>,
    ) -> Result<()> {
        let code = read(code)?;
        let oauth = self.client.oauth();
        let server = server_of(&oauth).await?;
        let grant = oauth.grant_login_with_qr_code().scan(&code);
        let mut progress = grant.subscribe_to_progress();
        let told = async {
            while let Some(now) = progress.next().await {
                let elsewhere =
                    login.granting(now, &server, &on_step, |QrProgress { check_code }| {
                        on_step(QrStep::TellCheckCode {
                            digits: digits(check_code),
                        });
                    });
                if let Some(sender) = elsewhere {
                    let _ = sender.cancel().await;
                }
            }
        };
        login.granted(until_done(grant.into_future(), told).await)?;
        on_step(QrStep::Done);
        Ok(())
    }
}

/// The account's OAuth 2.0 server, as it describes itself: where its pages are.
async fn server_of(
    oauth: &matrix_sdk::authentication::oauth::OAuth,
) -> Result<AuthorizationServerMetadata> {
    oauth
        .server_metadata()
        .await
        .map_err(|e| Error::SignIn(e.to_string()))
}

/// Runs `work` while `telling` tells of its progress; done when the work is. (The last of
/// its progress may not be told by then: the flows say they are done themselves.)
async fn until_done<T>(work: impl Future<Output = T>, telling: impl Future<Output = ()>) -> T {
    let work = pin!(work);
    let telling = pin!(telling);
    match select(work, telling).await {
        Either::Left((done, _)) => done,
        Either::Right(((), work)) => work.await,
    }
}

/// What the app tells the server of itself, for signing in by a code: a device that is
/// let in by another (the device authorization grant).
fn registration(home: &str, on_a_device: bool) -> Result<ClientRegistrationData> {
    let home = Url::parse(home).map_err(|_| Error::NotAnAddress)?;
    let mut about = ClientMetadata::new(
        if on_a_device {
            ApplicationType::Native
        } else {
            ApplicationType::Web
        },
        vec![OAuthGrantType::DeviceCode],
        Localized::new(home, []),
    );
    about.client_name = Some(Localized::new("Smaltino".to_owned(), []));
    let about = Raw::new(&about).map_err(|e| Error::SignIn(e.to_string()))?;
    Ok(ClientRegistrationData::new(about))
}

/// The app, once the new device is signed in.
async fn signed_in(
    client: matrix_sdk::Client,
    store: String,
    shared: Option<Arc<Shared>>,
) -> Result<App> {
    let signed_in = client.oauth().full_session().ok_or(Error::NotSignedIn)?;
    let session = Session {
        homeserver: client.homeserver().to_string(),
        store,
        matrix: matrix_sdk::authentication::matrix::MatrixSession {
            meta: signed_in.user.meta,
            tokens: signed_in.user.tokens,
        },
        oauth_client: Some(signed_in.client_id.as_str().to_owned()),
        renewals: 0,
    };
    App::shared_with_client(client, session, shared).await
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A server's description, with its issuer and its endpoints at these addresses.
    fn server(issuer: &str, endpoints: &str, account: Option<&str>) -> AuthorizationServerMetadata {
        let mut described = serde_json::json!({
            "issuer": issuer,
            "authorization_endpoint": format!("{endpoints}/authorize"),
            "token_endpoint": format!("{endpoints}/token"),
            "revocation_endpoint": format!("{endpoints}/revoke"),
            "device_authorization_endpoint": format!("{endpoints}/device"),
            "response_types_supported": ["code"],
            "response_modes_supported": ["query", "fragment"],
            "grant_types_supported": ["authorization_code", "refresh_token"],
            "code_challenge_methods_supported": ["S256"],
        });
        if let Some(account) = account {
            described["account_management_uri"] = account.into();
        }
        serde_json::from_value(described).unwrap()
    }

    /// A code of MSC4388, as any app writes it: its prefix, its version (3), who shows it
    /// (0 a new device, 1 one signed in), a key, where the two meet, and the homeserver's
    /// base URL.
    fn msc4388_code(intent: u8, base_url: &str) -> Vec<u8> {
        let rendezvous = "e8da6355-550b-4a32-a193-1619d9830668";
        [
            b"IO_ELEMENT_MSC4388".as_slice(),
            &[3, intent],
            &[7; 32],
            &[u8::try_from(rendezvous.len()).unwrap()],
            rendezvous.as_bytes(),
            &[u8::try_from(base_url.len()).unwrap()],
            base_url.as_bytes(),
        ]
        .concat()
    }

    #[test]
    fn a_code_shown_by_a_device_signed_in_names_where_to_sign_in_in_either_version() {
        let read = |bytes: &[u8]| homeserver_of(&QrCodeData::from_bytes(bytes).unwrap());
        // MSC4388's, shown by a device signed in: at the homeserver of its base URL.
        assert_eq!(
            read(&msc4388_code(1, "https://matrix-client.example.org/")).as_deref(),
            Some("https://matrix-client.example.org/")
        );
        // MSC4108's: at the server it names.
        let key = matrix_sdk_crypto::vodozemac::Curve25519PublicKey::from_bytes([7; 32]);
        let rendezvous = Url::parse(
            "https://example.org/_matrix/client/unstable/org.matrix.msc4108/rendezvous/abc",
        )
        .unwrap();
        let msc4108 = |data| QrCodeData::new_msc4108(key, rendezvous.clone(), data).to_bytes();
        let reciprocate = Msc4108IntentData::Reciprocate {
            server_name: "example.org".to_owned(),
        };
        assert_eq!(read(&msc4108(reciprocate)).as_deref(), Some("example.org"));
        // A code that a new device shows is for a device signed in to scan, in either version.
        assert_eq!(read(&msc4388_code(0, "https://example.org/")), None);
        assert_eq!(read(&msc4108(Msc4108IntentData::Login)), None);
    }

    #[test]
    fn a_new_device_is_approved_only_at_a_page_of_the_server() {
        let auth = server(
            "https://auth.example.org/",
            "https://auth.example.org/oauth2",
            None,
        );
        let page = |url: &str| of_the_server(&Url::parse(url).unwrap(), &auth);
        assert!(page("https://auth.example.org/link?code=ABCD"));
        assert!(page("https://AUTH.example.org:443/device"));
        for elsewhere in [
            "https://auth.example.org.evil.test/link",
            "https://evil.test/auth.example.org/link",
            "http://auth.example.org/link",
            "https://auth.example.org:8443/link",
            "javascript:alert(1)",
            "data:text/html,<form>",
            "intent://auth.example.org#Intent;scheme=https;end",
        ] {
            assert!(!page(elsewhere), "{elsewhere}");
        }
        // Where the issuer, the endpoints and the account's page are not on one host, each
        // of them is the server's.
        let split = server(
            "https://example.org/",
            "https://login.example.org",
            Some("https://account.example.org/manage"),
        );
        for own in [
            "https://example.org/x",
            "https://login.example.org/link",
            "https://account.example.org/",
        ] {
            assert!(of_the_server(&Url::parse(own).unwrap(), &split), "{own}");
        }
        assert!(!of_the_server(
            &Url::parse("https://other.example.org/").unwrap(),
            &split
        ));
    }
}
