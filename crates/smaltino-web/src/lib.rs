//! The browser face of the smaltino core.
//!
//! A thin translation layer: JavaScript calls in, plain objects go out through callbacks.
//! The shapes of those objects are the core's view models; their TypeScript definitions are
//! generated from the Rust types (see `scripts/build-web.sh`), and `web/src/core` wraps this
//! module in a typed API. No Matrix logic belongs here.
#![cfg(target_family = "wasm")]
#![recursion_limit = "256"]
// Methods are exported to JavaScript under camelCase names.
#![allow(clippy::unused_async)]

use std::{cell::RefCell, rc::Rc};

use js_sys::Function;
use serde::Serialize;
use smaltino_core::{
    App, Attachment, CallHandle, EmojiFile, Mention, OutgoingPreview, PackImage, Session,
    StoreConfig, Thumbnail, TimelineHandle,
};
use tracing_subscriber::{filter::Targets, layer::SubscriberExt, util::SubscriberInitExt};
use wasm_bindgen::prelude::*;

/// Prefix of the `IndexedDB` databases of every device signed in from this origin.
const STORE_BASE: &str = "smaltino";

#[wasm_bindgen(start)]
fn start() {
    console_error_panic_hook::set_once();
    let filter = log_filter();
    let layer = tracing_web::MakeWebConsoleWriter::new();
    let _ = tracing_subscriber::registry()
        .with(
            tracing_subscriber::fmt::layer()
                .with_ansi(false)
                .without_time()
                .with_writer(layer),
        )
        .with(filter)
        .try_init();
}

/// What goes to the browser console: warnings and errors from the SDK and the core, or
/// whatever the global `smaltinoLog` asks for, such as `warn,matrix_sdk::event_cache=trace`.
/// Whoever starts this module sets it first; the web app copies it from
/// `localStorage["smaltino.log"]`, which the worker this runs in cannot read itself.
fn log_filter() -> Targets {
    js_sys::Reflect::get(&js_sys::global(), &"smaltinoLog".into())
        .ok()
        .and_then(|filter| filter.as_string())
        .and_then(|filter| filter.parse().ok())
        .unwrap_or_else(|| Targets::new().with_default(tracing::Level::WARN))
}

// By value, to be handed to `map_err` as it is.
#[allow(clippy::needless_pass_by_value)]
fn js_error(e: smaltino_core::Error) -> JsError {
    JsError::new(&e.message())
}

/// As `js_error`, with the error's `name` telling apart what the page says in its own place:
/// of an address a new room was to have, `AddressTaken` or `AddressInvalid`; of someone in a
/// call whose SFU this device may not use, `MemberNotSecure` (said beside the call); of a pack
/// that is to be saved, `PackTooLarge` (trying again does not help); of a picture that cannot
/// go into a pack, or with a message, `PictureRefused` (the others chosen with it can); of a
/// call that was not begun for somebody's changed identity, `CallNotBegun` (its message the
/// whole sentence to show).
fn named_js_error(e: smaltino_core::Error) -> JsValue {
    let name = match &e {
        smaltino_core::Error::RoomAddressTaken(_) => Some("AddressTaken"),
        smaltino_core::Error::RoomAddressInvalid(_) => Some("AddressInvalid"),
        smaltino_core::Error::MemberCallNotSecure(_) => Some("MemberNotSecure"),
        smaltino_core::Error::PackTooLarge => Some("PackTooLarge"),
        smaltino_core::Error::PictureRefused(..) => Some("PictureRefused"),
        smaltino_core::Error::CallNotBegun(_) => Some("CallNotBegun"),
        _ => None,
    };
    let error = JsValue::from(js_error(e));
    if let Some(name) = name {
        // (An Error's name can be set: this cannot fail.)
        let _ = js_sys::Reflect::set(&error, &"name".into(), &name.into());
    }
    error
}

/// As `js_error`, for one of the account's own actions (its password, deleting it, signing its
/// devices out, its email addresses, its recovery), for joining a room and for changing a poll,
/// with a server not reached and a refusal told apart (`smaltino_core::Failure`) by the error's
/// `name`, for the page to say them in plain words of its own (as `ClientError::NoConnection`
/// and `Refused` in the app's bindings): `NoConnection`, its message what the core said, for the console, never
/// for the page, as it names the request's address; `Refused`, its message what the server said
/// in its own words, empty where it said nothing.
// By value, to be handed to `map_err` as it is.
#[allow(clippy::needless_pass_by_value)]
fn account_js_error(e: smaltino_core::Error) -> JsValue {
    let (name, message) = match e.failure() {
        smaltino_core::Failure::NoConnection => {
            let said = e.message();
            tracing::warn!("the server was not reached: {said}");
            ("NoConnection", said)
        }
        smaltino_core::Failure::Refused(words) => {
            tracing::warn!("the server refused: {}", e.message());
            ("Refused", words.unwrap_or_default())
        }
        smaltino_core::Failure::Other => return JsValue::from(js_error(e)),
    };
    let error = JsValue::from(JsError::new(&message));
    // (An Error's name can be set: this cannot fail.)
    let _ = js_sys::Reflect::set(&error, &"name".into(), &name.into());
    error
}

/// For a value from the page that is not of the shape a call takes.
#[allow(clippy::needless_pass_by_value)]
fn shape_error(e: serde_wasm_bindgen::Error) -> JsError {
    JsError::new(&e.to_string())
}

/// A decoding error can include the value it rejected, such as a local file name.
fn emoji_input<T: serde::de::DeserializeOwned>(value: JsValue) -> Result<T, JsError> {
    serde_wasm_bindgen::from_value(value).map_err(|_| JsError::new("invalid emoji import data"))
}

/// Wraps a JavaScript function as a core callback that receives `T` as a plain object.
fn callback<T: Serialize + 'static>(f: Function) -> Box<dyn Fn(T)> {
    let serializer = serde_wasm_bindgen::Serializer::json_compatible();
    Box::new(move |value: T| match value.serialize(&serializer) {
        Ok(js) => {
            if let Err(e) = f.call1(&JsValue::NULL, &js) {
                web_sys_log(&e);
            }
        }
        Err(e) => tracing::error!("could not pass a value to JavaScript: {e}"),
    })
}

/// Converts a value to a plain JavaScript object (or null).
fn to_js<T: Serialize>(value: &T) -> Result<JsValue, JsError> {
    value
        .serialize(&serde_wasm_bindgen::Serializer::json_compatible())
        .map_err(shape_error)
}

fn web_sys_log(value: &JsValue) {
    tracing::error!("a JavaScript callback threw: {value:?}");
}

/// A running stream of callbacks. `cancel()` (or `free()`) stops it.
///
/// Nothing exported from this file takes `&mut self`: `wasm-bindgen` throws when such a
/// method is called while an `async` method of the same object is still running, and
/// stopping or closing must work at any moment.
#[wasm_bindgen]
pub struct Subscription(RefCell<Option<smaltino_core::Subscription>>);

impl Subscription {
    fn new(inner: smaltino_core::Subscription) -> Self {
        Self(RefCell::new(Some(inner)))
    }
}

#[wasm_bindgen]
impl Subscription {
    pub fn cancel(&self) {
        self.0.borrow_mut().take();
    }
}

/// The room list being kept up to date. `cancel()` (or `free()`) stops it.
#[wasm_bindgen]
pub struct RoomListSubscription(RefCell<Option<smaltino_core::RoomListHandle>>);

#[wasm_bindgen]
impl RoomListSubscription {
    /// Narrows the list down to the rooms whose name contains `text`; an empty text brings
    /// the whole list back.
    pub fn find(&self, text: &str) {
        if let Some(list) = &*self.0.borrow() {
            list.find(text);
        }
    }

    #[wasm_bindgen(js_name = setFilter)]
    pub fn set_filter(&self, filters: JsValue, room_ids: JsValue) -> Result<(), JsError> {
        if let Some(list) = &*self.0.borrow() {
            list.set_filter(
                serde_wasm_bindgen::from_value(filters).map_err(shape_error)?,
                serde_wasm_bindgen::from_value(room_ids).map_err(shape_error)?,
            );
        }
        Ok(())
    }

    /// Adds the next rooms to the list, if there are any.
    #[wasm_bindgen(js_name = showMore)]
    pub fn show_more(&self) {
        if let Some(list) = &*self.0.borrow() {
            list.show_more();
        }
    }

    pub fn cancel(&self) {
        self.0.borrow_mut().take();
    }
}

/// For the web app's tests: the room lists asked for from now on start with `rooms` rooms
/// and add as many each time more are asked for; 0 for the usual two hundred again. Given
/// by the worker as it starts, where the page was told to (web/src/core/index.ts). See
/// `smaltino_core::set_room_page`.
#[wasm_bindgen(js_name = setRoomPage)]
pub fn set_room_page(rooms: u32) {
    smaltino_core::set_room_page(usize::try_from(rooms).unwrap_or(usize::MAX));
}

/// Whether the page may use plain HTTP with servers that are not on the device: in a
/// development build, unless a test asked for the released behaviour; never in the web app as
/// published. Given by the worker as it starts (web/src/core/index.ts). See
/// `smaltino_core::allow_plain_http`.
#[wasm_bindgen(js_name = allowPlainHttp)]
pub fn allow_plain_http(allowed: bool) {
    smaltino_core::allow_plain_http(allowed);
}

/// The words of the language the page speaks, for what the core says itself (why something
/// could not be done, and the like): its table of that language, by English wording
/// (web/src/i18n), as an object; empty for English. Given by the worker as it starts, before
/// the core says anything. See `smaltino_core::words`.
#[wasm_bindgen(js_name = useWords)]
pub fn use_words(words: JsValue) -> Result<(), JsError> {
    let words: std::collections::HashMap<String, String> =
        serde_wasm_bindgen::from_value(words).map_err(shape_error)?;
    smaltino_core::use_words(words);
    Ok(())
}

/// Resolves to a `SignInWays`: how one can sign in at a server.
#[wasm_bindgen(js_name = signInWays)]
pub async fn sign_in_ways(homeserver: String) -> Result<JsValue, JsError> {
    to_js(
        &smaltino_core::sign_in_ways(&homeserver)
            .await
            .map_err(js_error)?,
    )
}

/// What to tell the user about the event `event_id` in the room `room_id`, for which this
/// browser was woken (Web Push) while no page of the site has the stores open: for the
/// service worker (`web/public/sw.js`), which sees to that. `session` is the string `session`
/// returned; the answer is `{ woken, renewed }`, `woken` a `Woken` of the core
/// (`{ kind: "announce", announcement, noisy }`, `"call"` with `ring`, `"nothing"` or
/// `"unknown"`) and `renewed`, where the session's tokens had run out and were renewed, the
/// string to keep in place of `session` before it is asked with again. Within `within_ms`,
/// but for a renewal under way then, which is waited for six seconds more at most.
#[wasm_bindgen(js_name = announcementFor)]
pub async fn announcement_for(
    session: String,
    room_id: String,
    event_id: String,
    within_ms: u32,
) -> Result<JsValue, JsError> {
    let session = Session::from_json(&session).map_err(js_error)?;
    let answer = smaltino_core::answer_in_browser(
        session,
        &room_id,
        &event_id,
        std::time::Duration::from_millis(within_ms.into()),
    )
    .await;
    to_js(&answer)
}

/// What became of the ring `event_id` in `room_id`, of which [`announcement_for`] told,
/// while the service worker (`web/public/sw.js`) shows it: the homeserver is asked every
/// second until the one who called gave up (`"GivenUp"`), the user answered it or declined
/// it on a device of theirs (`"Answered"`, `"Declined"`), or `within_ms` is up
/// (`"Unknown"`, as for anything that fails). Nothing pushes the one who called giving up
/// (`ring_end.rs` in the core). Only the access token of `session` (the string kept for the
/// worker) is used: no store is opened, so a page of the site may hold the stores meanwhile.
#[wasm_bindgen(js_name = ringEndFor)]
pub async fn ring_end_for(
    session: String,
    room_id: String,
    event_id: String,
    within_ms: u32,
) -> Result<JsValue, JsError> {
    let session = Session::from_json(&session).map_err(js_error)?;
    let end = smaltino_core::ring_end(
        &session,
        &room_id,
        &event_id,
        std::time::Duration::from_millis(within_ms.into()),
    )
    .await;
    to_js(&end)
}

/// Begins a sign-in at the server's own page: see `App::begin_oauth`. `comes_back_to` is
/// a page of this site, `home` the site itself.
#[wasm_bindgen(js_name = beginOauth)]
pub async fn begin_oauth(
    homeserver: String,
    comes_back_to: String,
    home: String,
) -> Result<OAuthSignIn, JsError> {
    let store = StoreConfig {
        base: STORE_BASE.to_owned(),
        key: None,
    };
    let begun = App::begin_oauth(&store, &homeserver, &comes_back_to, &home, false)
        .await
        .map_err(js_error)?;
    Ok(OAuthSignIn(RefCell::new(Some(begun))))
}

/// Begins making an account at the server's own page: see `App::begin_signup`. What it is
/// given, and what comes after, are as with `begin_oauth`.
#[wasm_bindgen(js_name = beginSignup)]
pub async fn begin_signup(
    homeserver: String,
    comes_back_to: String,
    home: String,
) -> Result<OAuthSignIn, JsError> {
    let store = StoreConfig {
        base: STORE_BASE.to_owned(),
        key: None,
    };
    let begun = App::begin_signup(&store, &homeserver, &comes_back_to, &home, false)
        .await
        .map_err(js_error)?;
    Ok(OAuthSignIn(RefCell::new(Some(begun))))
}

/// Begins a sign-in the older way through a browser (single sign-on): see `App::begin_sso`.
#[wasm_bindgen(js_name = beginSso)]
pub async fn begin_sso(
    homeserver: String,
    comes_back_to: String,
    device_name: String,
) -> Result<OAuthSignIn, JsError> {
    let store = StoreConfig {
        base: STORE_BASE.to_owned(),
        key: None,
    };
    let begun = App::begin_sso(&store, &homeserver, &comes_back_to, &device_name)
        .await
        .map_err(js_error)?;
    Ok(OAuthSignIn(RefCell::new(Some(begun))))
}

/// Begins signing in again at the server's own page as the device of `session` (the string
/// `session` returned), whose sign-in the server ended but kept: see `App::begin_oauth_again`.
#[wasm_bindgen(js_name = beginOauthAgain)]
pub async fn begin_oauth_again(
    session: String,
    comes_back_to: String,
    home: String,
) -> Result<OAuthSignIn, JsError> {
    let session = Session::from_json(&session).map_err(js_error)?;
    let begun = App::begin_oauth_again(session, None, &comes_back_to, &home, false)
        .await
        .map_err(js_error)?;
    Ok(OAuthSignIn(RefCell::new(Some(begun))))
}

/// The same the older way (single sign-on): see `App::begin_sso_again`.
#[wasm_bindgen(js_name = beginSsoAgain)]
pub async fn begin_sso_again(
    session: String,
    comes_back_to: String,
) -> Result<OAuthSignIn, JsError> {
    let session = Session::from_json(&session).map_err(js_error)?;
    let begun = App::begin_sso_again(session, None, &comes_back_to)
        .await
        .map_err(js_error)?;
    Ok(OAuthSignIn(RefCell::new(Some(begun))))
}

/// Stops a call that takes long and was given this: see `smaltino_core::Stopper`.
#[wasm_bindgen]
pub struct Stopper(smaltino_core::Stopper);

#[wasm_bindgen]
impl Stopper {
    #[wasm_bindgen(constructor)]
    #[allow(clippy::new_without_default)]
    pub fn new() -> Stopper {
        Stopper(smaltino_core::Stopper::default())
    }

    /// False where it comes too late: the call goes on to its end then.
    pub fn stop(&self) -> bool {
        self.0.stop()
    }
}

/// A sign-in at the server's own page that has begun.
#[wasm_bindgen]
pub struct OAuthSignIn(RefCell<Option<smaltino_core::OAuthSignIn>>);

/// One QR sign-in, from either side: see `smaltino_core::QrLogin`. `on_step` receives each
/// step as a `QrStep`.
#[wasm_bindgen]
pub struct QrLogin(Rc<smaltino_core::QrLogin>);

#[wasm_bindgen]
impl QrLogin {
    #[wasm_bindgen(constructor)]
    #[allow(clippy::new_without_default)]
    pub fn new() -> QrLogin {
        QrLogin(Rc::new(smaltino_core::QrLogin::new()))
    }

    /// The two digits the other device shows, typed in here.
    #[wasm_bindgen(js_name = enterCheckCode)]
    pub async fn enter_check_code(&self, typed: String) -> Result<(), JsError> {
        self.0.enter_check_code(&typed).await.map_err(js_error)
    }

    /// The page to approve the new device at has been opened.
    #[wasm_bindgen(js_name = approvalOpened)]
    pub async fn approval_opened(&self) -> Result<(), JsError> {
        self.0.approval_opened().await.map_err(js_error)
    }

    /// Gives up, where the other device can still be told so.
    pub async fn cancel(&self) {
        self.0.cancel().await;
    }

    /// As a new device that shows a code: signs in at `homeserver`.
    #[wasm_bindgen(js_name = signInShowing)]
    pub async fn sign_in_showing(
        &self,
        homeserver: String,
        home: String,
        on_step: Function,
    ) -> Result<Client, JsError> {
        let store = StoreConfig {
            base: STORE_BASE.to_owned(),
            key: None,
        };
        let app = self
            .0
            .sign_in_showing(&store, &homeserver, &home, false, callback(on_step))
            .await
            .map_err(js_error)?;
        Ok(Client { app: Rc::new(app) })
    }

    /// As a new device that has scanned a code: signs in at the server the code names.
    #[wasm_bindgen(js_name = signInScanned)]
    pub async fn sign_in_scanned(
        &self,
        code: Vec<u8>,
        home: String,
        on_step: Function,
    ) -> Result<Client, JsError> {
        let store = StoreConfig {
            base: STORE_BASE.to_owned(),
            key: None,
        };
        let app = self
            .0
            .sign_in_scanned(&store, &code, &home, false, callback(on_step))
            .await
            .map_err(js_error)?;
        Ok(Client { app: Rc::new(app) })
    }
}

#[wasm_bindgen]
impl OAuthSignIn {
    /// The address to show in a browser window.
    pub fn url(&self) -> Result<String, JsError> {
        let begun = self.0.borrow();
        let begun = begun
            .as_ref()
            .ok_or_else(|| JsError::new(&smaltino_core::words::t("this sign-in is over")))?;
        Ok(begun.url().to_owned())
    }

    /// Whether `came_back_with` is the answer to this sign-in: see
    /// `smaltino_core::OAuthSignIn::answers`. Anything else is passed over.
    #[allow(clippy::needless_pass_by_value)] // (wasm-bindgen hands over owned strings)
    pub fn answers(&self, came_back_with: String) -> bool {
        self.0
            .borrow()
            .as_ref()
            .is_some_and(|begun| begun.answers(&came_back_with))
    }

    /// Completes the sign-in with the address the browser came back with. One that is not
    /// its answer fails, and leaves the sign-in waiting for its answer.
    pub async fn finish(&self, came_back_with: String) -> Result<Client, JsError> {
        if !self.answers(came_back_with.clone()) {
            return Err(js_error(smaltino_core::Error::NotTheAnswer));
        }
        let begun = self.0.borrow_mut().take();
        let begun =
            begun.ok_or_else(|| JsError::new(&smaltino_core::words::t("this sign-in is over")))?;
        let app = begun.finish(&came_back_with).await.map_err(js_error)?;
        Ok(Client { app: Rc::new(app) })
    }
}

/// One signed-in device.
#[wasm_bindgen]
pub struct Client {
    app: Rc<App>,
}

#[wasm_bindgen]
impl Client {
    /// Signs in with a password as a new device.
    pub async fn login(
        homeserver: String,
        username: String,
        password: String,
        device_name: String,
    ) -> Result<Client, JsError> {
        let store = StoreConfig {
            base: STORE_BASE.to_owned(),
            key: None,
        };
        let app = App::login(&store, &homeserver, &username, &password, &device_name)
            .await
            .map_err(js_error)?;
        Ok(Self { app: Rc::new(app) })
    }

    /// Signs in again with a password as the device of `session` (the string `session`
    /// returned), whose sign-in the server ended but kept: see `App::login_again`. The
    /// device keeps its keys and its databases.
    #[wasm_bindgen(js_name = loginAgain)]
    pub async fn login_again(session: String, password: String) -> Result<Client, JsError> {
        let session = Session::from_json(&session).map_err(js_error)?;
        let app = App::login_again(session, None, &password)
            .await
            .map_err(js_error)?;
        Ok(Self { app: Rc::new(app) })
    }

    /// Resumes from the string that `session` returned in an earlier page load.
    pub async fn restore(session: String) -> Result<Client, JsError> {
        let session = Session::from_json(&session).map_err(js_error)?;
        let app = App::restore(session, None).await.map_err(js_error)?;
        Ok(Self { app: Rc::new(app) })
    }

    /// Everything needed to `restore` later, as an opaque string. Contains the access token.
    #[wasm_bindgen(getter)]
    pub fn session(&self) -> String {
        self.app.session().to_json()
    }

    /// Name prefix of this device's `IndexedDB` databases, for deleting them after logout.
    #[wasm_bindgen(getter, js_name = storeName)]
    pub fn store_name(&self) -> String {
        self.app.session().store.clone()
    }

    #[wasm_bindgen(getter, js_name = userId)]
    pub fn user_id(&self) -> String {
        self.app.user_id().to_owned()
    }

    #[wasm_bindgen(js_name = diagnosticLog)]
    pub fn diagnostic_log(&self) -> String {
        self.app.diagnostic_log()
    }

    #[wasm_bindgen(getter, js_name = deviceId)]
    pub fn device_id(&self) -> String {
        self.app.device_id().to_owned()
    }

    #[wasm_bindgen(js_name = startSync)]
    pub async fn start_sync(&self) {
        self.app.start_sync().await;
    }

    #[wasm_bindgen(js_name = stopSync)]
    pub async fn stop_sync(&self) {
        self.app.stop_sync().await;
    }

    /// `on_change` receives, at every renewal of the session's tokens, the string to keep
    /// in place of what `session` returned before.
    #[wasm_bindgen(js_name = subscribeSession)]
    pub fn subscribe_session(&self, on_change: Function) -> Subscription {
        Subscription::new(self.app.subscribe_session(callback(on_change)))
    }

    /// `on_change` receives the Matrix IDs of those whose profile (and so perhaps their
    /// status) changed, where the server sends profiles along with sync.
    #[wasm_bindgen(js_name = subscribeProfileChanges)]
    pub fn subscribe_profile_changes(&self, on_change: Function) -> Subscription {
        Subscription::new(self.app.subscribe_profile_changes(callback(on_change)))
    }

    /// Upgrades a room to the version the server makes rooms of now; resolves to the new
    /// room's ID. The members of a room not anyone may join are invited to the new one.
    #[wasm_bindgen(js_name = upgradeRoom)]
    pub async fn upgrade_room(&self, room_id: String) -> Result<String, JsError> {
        self.app.upgrade_room(&room_id).await.map_err(js_error)
    }

    /// Goes where a room was moved to by an upgrade, joining it if need be; resolves to its ID.
    #[wasm_bindgen(js_name = followUpgrade)]
    pub async fn follow_upgrade(&self, room_id: String) -> Result<String, JsError> {
        self.app.follow_upgrade(&room_id).await.map_err(js_error)
    }

    /// As the device signed in, showing a code for a new device to scan: lets it in.
    #[wasm_bindgen(js_name = grantShowing)]
    pub async fn grant_showing(&self, login: &QrLogin, on_step: Function) -> Result<(), JsError> {
        self.app
            .grant_showing(&login.0, callback(on_step))
            .await
            .map_err(js_error)
    }

    /// As the device signed in, having scanned the code a new device shows: lets it in.
    #[wasm_bindgen(js_name = grantScanned)]
    pub async fn grant_scanned(
        &self,
        login: &QrLogin,
        code: Vec<u8>,
        on_step: Function,
    ) -> Result<(), JsError> {
        self.app
            .grant_scanned(&login.0, &code, callback(on_step))
            .await
            .map_err(js_error)
    }

    /// Asks to join the room at `address`, with why if `reason` says; resolves to its ID.
    pub async fn knock(&self, address: String, reason: Option<String>) -> Result<String, JsValue> {
        self.app
            .knock(&address, reason)
            .await
            .map_err(account_js_error)
    }

    /// `on_update` receives those asking to join a room (`JoinRequest[]`), now and whenever
    /// that changes.
    #[wasm_bindgen(js_name = subscribeJoinRequests)]
    pub fn subscribe_join_requests(
        &self,
        room_id: &str,
        on_update: Function,
    ) -> Result<Subscription, JsError> {
        self.app
            .subscribe_join_requests(room_id, callback(on_update))
            .map(Subscription::new)
            .map_err(js_error)
    }

    /// Lets someone who asked into a room, or refuses them, with why if `reason` says.
    #[wasm_bindgen(js_name = answerJoinRequest)]
    pub async fn answer_join_request(
        &self,
        room_id: String,
        user_id: String,
        let_in: bool,
        reason: Option<String>,
    ) -> Result<(), JsError> {
        self.app
            .answer_join_request(&room_id, &user_id, let_in, reason)
            .await
            .map_err(js_error)
    }

    /// Resolves to how the user wants pictures (`PictureRules`), kept with the account.
    #[wasm_bindgen(js_name = pictureRules)]
    pub async fn picture_rules(&self) -> Result<JsValue, JsError> {
        to_js(&self.app.picture_rules().await.map_err(js_error)?)
    }

    /// When pictures and videos in conversations show by themselves (a `ShowMedia`), for
    /// every device; resolves to the rules then.
    #[wasm_bindgen(js_name = setMediaShown)]
    pub async fn set_media_shown(&self, media: JsValue) -> Result<JsValue, JsError> {
        let media = serde_wasm_bindgen::from_value(media).map_err(shape_error)?;
        to_js(&self.app.set_media_shown(media).await.map_err(js_error)?)
    }

    /// Whether invitations show the pictures of the room and of who invited; resolves to
    /// the rules then.
    #[wasm_bindgen(js_name = setInvitePictures)]
    pub async fn set_invite_pictures(&self, shown: bool) -> Result<JsValue, JsError> {
        to_js(
            &self
                .app
                .set_invite_pictures(shown)
                .await
                .map_err(js_error)?,
        )
    }

    /// `on_update` receives how the user wants pictures (`PictureRules`), now and on every
    /// change.
    #[wasm_bindgen(js_name = subscribePictureRules)]
    pub async fn subscribe_picture_rules(
        &self,
        on_update: Function,
    ) -> Result<Subscription, JsError> {
        self.app
            .subscribe_picture_rules(callback(on_update))
            .await
            .map(Subscription::new)
            .map_err(js_error)
    }

    /// Resolves to the theme chosen for the account (`ThemeChoice`).
    #[wasm_bindgen(js_name = themeChoice)]
    pub async fn theme_choice(&self) -> Result<JsValue, JsError> {
        to_js(&self.app.theme_choice().await)
    }

    /// Chooses the theme (a `ThemeChoice`) for every device of the account.
    #[wasm_bindgen(js_name = setThemeChoice)]
    pub async fn set_theme_choice(&self, choice: JsValue) -> Result<(), JsError> {
        let choice = serde_wasm_bindgen::from_value(choice).map_err(shape_error)?;
        self.app.set_theme_choice(choice).await.map_err(js_error)
    }

    /// `on_change` receives the user's own lists of conversations (`OwnList[]`), now and on
    /// every change, also of what is unread in them.
    #[wasm_bindgen(js_name = subscribeOwnLists)]
    pub async fn subscribe_own_lists(&self, on_change: Function) -> Subscription {
        Subscription::new(self.app.subscribe_own_lists(callback(on_change)).await)
    }

    /// Makes a list of the user's own with nothing in it yet. Resolves to its name as it is
    /// kept.
    #[wasm_bindgen(js_name = makeOwnList)]
    pub async fn make_own_list(&self, name: String) -> Result<String, JsError> {
        self.app.make_own_list(&name).await.map_err(js_error)
    }

    /// Gives a list another name. Resolves to it as it is kept.
    #[wasm_bindgen(js_name = renameOwnList)]
    pub async fn rename_own_list(&self, name: String, to: String) -> Result<String, JsError> {
        self.app.rename_own_list(&name, &to).await.map_err(js_error)
    }

    /// Deletes a list; its conversations stay as they are.
    #[wasm_bindgen(js_name = deleteOwnList)]
    pub async fn delete_own_list(&self, name: String) -> Result<(), JsError> {
        self.app.delete_own_list(&name).await.map_err(js_error)
    }

    /// Puts the lists in this order.
    #[wasm_bindgen(js_name = orderOwnLists)]
    pub async fn order_own_lists(&self, names: Vec<String>) -> Result<(), JsError> {
        self.app.order_own_lists(names).await.map_err(js_error)
    }

    /// Has a list hold `chosen` of the conversations that were `shown` to choose from; the
    /// others are left as they are.
    #[wasm_bindgen(js_name = chooseInOwnList)]
    pub async fn choose_in_own_list(
        &self,
        name: String,
        shown: Vec<String>,
        chosen: Vec<String>,
    ) -> Result<(), JsError> {
        self.app
            .choose_in_own_list(&name, shown, chosen)
            .await
            .map_err(js_error)
    }

    /// `on_change` receives the theme chosen for the account (`ThemeChoice`), now and on
    /// every change.
    #[wasm_bindgen(js_name = subscribeThemeChoice)]
    pub async fn subscribe_theme_choice(
        &self,
        on_change: Function,
    ) -> Result<Subscription, JsError> {
        self.app
            .subscribe_theme_choice(callback(on_change))
            .await
            .map(Subscription::new)
            .map_err(js_error)
    }

    /// Resolves to the ID of a room's first event at or after `timestamp` (milliseconds; 0
    /// for its very start), or null where nothing was said since: for going to a date.
    #[wasm_bindgen(js_name = eventAt)]
    pub async fn event_at(
        &self,
        room_id: String,
        timestamp: f64,
    ) -> Result<Option<String>, JsError> {
        // (A number from JavaScript: whole milliseconds, never below zero.)
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let at = timestamp.max(0.0) as u64;
        self.app.event_at(&room_id, at).await.map_err(js_error)
    }

    /// Resolves to a room's conversation over `period` (an `ExportPeriod`; all of it where
    /// it gives nothing), oldest first (`ExportedEvent[]`); `on_progress` is called with an
    /// `ExportProgress` as it goes.
    #[wasm_bindgen(js_name = exportRoom)]
    pub async fn export_room(
        &self,
        room_id: String,
        period: JsValue,
        on_progress: Function,
    ) -> Result<JsValue, JsError> {
        let period: smaltino_core::ExportPeriod =
            serde_wasm_bindgen::from_value(period).map_err(shape_error)?;
        to_js(
            &self
                .app
                .export_room(&room_id, period, callback(on_progress))
                .await
                .map_err(js_error)?,
        )
    }

    /// "Try again" for a room where sending to several went wrong: what waits there of it
    /// (`SentTo.waiting`) is sent once more, in its place; resolves to a `SentTo`.
    #[wasm_bindgen(js_name = sendAgain)]
    pub async fn send_again(
        &self,
        room_id: String,
        waiting: Vec<String>,
    ) -> Result<JsValue, JsError> {
        to_js(&self.app.send_again(&room_id, &waiting).await)
    }

    /// Resolves to a room's conversation over `period` as JSON.
    #[wasm_bindgen(js_name = exportRoomJson)]
    pub async fn export_room_json(
        &self,
        room_id: String,
        period: JsValue,
        on_progress: Function,
    ) -> Result<String, JsError> {
        let period: smaltino_core::ExportPeriod =
            serde_wasm_bindgen::from_value(period).map_err(shape_error)?;
        self.app
            .export_room_json(&room_id, period, callback(on_progress))
            .await
            .map_err(js_error)
    }

    /// Starts sharing the user's place in a room for `minutes` (live location); the places
    /// follow by `shareLocationNow`.
    #[wasm_bindgen(js_name = startSharingLocation)]
    pub async fn start_sharing_location(
        &self,
        room_id: String,
        minutes: u32,
    ) -> Result<(), JsError> {
        self.app
            .start_sharing_location(&room_id, minutes)
            .await
            .map_err(js_error)
    }

    /// Tells a room where the user is now, in a share going on there.
    #[wasm_bindgen(js_name = shareLocationNow)]
    pub async fn share_location_now(
        &self,
        room_id: String,
        latitude: f64,
        longitude: f64,
        uncertainty: Option<f64>,
    ) -> Result<(), JsError> {
        self.app
            .share_location_now(&room_id, latitude, longitude, uncertainty)
            .await
            .map_err(js_error)
    }

    /// Stops sharing the user's place in a room.
    #[wasm_bindgen(js_name = stopSharingLocation)]
    pub async fn stop_sharing_location(&self, room_id: String) -> Result<(), JsError> {
        self.app
            .stop_sharing_location(&room_id)
            .await
            .map_err(js_error)
    }

    /// Resolves to the rooms the user shares their place in now (`LocationShare[]`).
    #[wasm_bindgen(js_name = sharingLocation)]
    pub async fn sharing_location(&self) -> Result<JsValue, JsError> {
        to_js(&self.app.sharing_location().await.map_err(js_error)?)
    }

    /// Resolves to someone's `Status` (the user's own too), or null.
    #[wasm_bindgen(js_name = statusOf)]
    pub async fn status_of(&self, user_id: String) -> Result<JsValue, JsError> {
        to_js(&self.app.status_of(&user_id).await.map_err(js_error)?)
    }

    /// Sets the user's own status (a `Status`), or with null takes it away.
    #[wasm_bindgen(js_name = setStatus)]
    pub async fn set_status(&self, status: JsValue) -> Result<(), JsError> {
        let status = if status.is_null() || status.is_undefined() {
            None
        } else {
            Some(serde_wasm_bindgen::from_value(status).map_err(shape_error)?)
        };
        self.app.set_status(status).await.map_err(js_error)
    }

    /// `on_change` receives a `SyncState`.
    #[wasm_bindgen(js_name = subscribeSyncState)]
    pub fn subscribe_sync_state(&self, on_change: Function) -> Subscription {
        Subscription::new(self.app.subscribe_sync_state(callback(on_change)))
    }

    /// `on_change` receives an `AccountState`: whether the server's admin locked or
    /// suspended the account (`App::subscribe_account_state`).
    #[wasm_bindgen(js_name = subscribeAccountState)]
    pub fn subscribe_account_state(&self, on_change: Function) -> Subscription {
        Subscription::new(self.app.subscribe_account_state(callback(on_change)))
    }

    /// `on_change` receives whether the app is catching up with the server, a boolean: see
    /// `App::subscribe_catching_up`.
    #[wasm_bindgen(js_name = subscribeCatchingUp)]
    pub fn subscribe_catching_up(&self, on_change: Function) -> Subscription {
        Subscription::new(self.app.subscribe_catching_up(callback(on_change)))
    }

    /// Resolves once the app has caught up with the server, to whether it has: see
    /// `App::caught_up`.
    #[wasm_bindgen(js_name = caughtUp)]
    pub async fn caught_up(&self) -> bool {
        self.app.caught_up().await
    }

    /// `on_update` receives the room list as a `RoomList`: its first rooms, and whether
    /// there are more. The object that is returned narrows the list down and asks for more.
    #[wasm_bindgen(js_name = subscribeRooms)]
    pub fn subscribe_rooms(&self, on_update: Function) -> RoomListSubscription {
        RoomListSubscription(RefCell::new(Some(
            self.app.subscribe_rooms(callback(on_update)),
        )))
    }

    #[wasm_bindgen(js_name = subscribeFilteredRooms)]
    pub fn subscribe_filtered_rooms(
        &self,
        filters: JsValue,
        room_ids: JsValue,
        query: &str,
        on_update: Function,
    ) -> Result<RoomListSubscription, JsError> {
        let handle = self.app.subscribe_filtered_rooms(
            serde_wasm_bindgen::from_value(filters).map_err(shape_error)?,
            serde_wasm_bindgen::from_value(room_ids).map_err(shape_error)?,
            query,
            callback(on_update),
        );
        Ok(RoomListSubscription(RefCell::new(Some(handle))))
    }

    /// `on_update` receives all loaded items of the room as `TimelineItem[]`.
    #[wasm_bindgen(js_name = openTimeline)]
    pub async fn open_timeline(
        &self,
        room_id: String,
        on_update: Function,
    ) -> Result<Timeline, JsError> {
        let handle = self
            .app
            .open_timeline(&room_id, callback(on_update))
            .await
            .map_err(js_error)?;
        Ok(Timeline {
            handle: RefCell::new(Some(Rc::new(handle))),
        })
    }

    /// For the conversation on screen: as `openTimeline`, but `on_changes` receives what
    /// changed, as `TimelineChange[]`: all loaded items at first, as one `reset`; then the
    /// changes that turn the list it has into the new one, to be made in order, each to the
    /// list as the one before left it. Items no change names are as they were: the page keeps
    /// its objects for them. Not called where nothing changed; a change that does not fit the
    /// list (an `at` beyond its end) should never come, and `Timeline.resend` sends the whole
    /// again.
    #[wasm_bindgen(js_name = openTimelineChanges)]
    pub async fn open_timeline_changes(
        &self,
        room_id: String,
        on_changes: Function,
    ) -> Result<Timeline, JsError> {
        let handle = self
            .app
            .open_timeline_changes(&room_id, callback(on_changes))
            .await
            .map_err(js_error)?;
        Ok(Timeline {
            handle: RefCell::new(Some(Rc::new(handle))),
        })
    }

    /// Joins the call of a room, or starts it. `on_update` receives a `CallUpdate` for
    /// whatever happens in it: our own standing, who is in it, the keys media is encrypted
    /// with, and its end. The media is the page's to see to.
    #[wasm_bindgen(js_name = joinCall)]
    pub async fn join_call(&self, room_id: String, on_update: Function) -> Result<Call, JsValue> {
        let handle = self
            .app
            .join_call(&room_id, callback(on_update))
            .await
            .map_err(named_js_error)?;
        Ok(Call {
            handle: RefCell::new(Some(Rc::new(handle))),
        })
    }

    /// The encrypted conversation with just this person, made if `make`: see
    /// `App::direct_call_room`.
    #[wasm_bindgen(js_name = directCallRoom)]
    pub async fn direct_call_room(
        &self,
        user_id: String,
        make: bool,
    ) -> Result<Option<String>, JsError> {
        self.app
            .direct_call_room(&user_id, make)
            .await
            .map_err(js_error)
    }

    /// Calls one person: see `App::join_person_call`.
    #[wasm_bindgen(js_name = joinPersonCall)]
    pub async fn join_person_call(
        &self,
        room_id: String,
        user_id: String,
        video: bool,
        on_update: Function,
    ) -> Result<Call, JsValue> {
        let handle = self
            .app
            .join_person_call(&room_id, &user_id, video, callback(on_update))
            .await
            .map_err(named_js_error)?;
        Ok(Call {
            handle: RefCell::new(Some(Rc::new(handle))),
        })
    }

    /// `on_update` receives the part of the room around one of its events, as
    /// `TimelineItem[]`.
    #[wasm_bindgen(js_name = openTimelineAt)]
    pub async fn open_timeline_at(
        &self,
        room_id: String,
        event_id: String,
        on_update: Function,
    ) -> Result<Timeline, JsError> {
        let handle = self
            .app
            .open_timeline_at(&room_id, &event_id, callback(on_update))
            .await
            .map_err(js_error)?;
        Ok(Timeline {
            handle: RefCell::new(Some(Rc::new(handle))),
        })
    }

    /// As `openTimelineAt`, with `on_changes` as in `openTimelineChanges`.
    #[wasm_bindgen(js_name = openTimelineAtChanges)]
    pub async fn open_timeline_at_changes(
        &self,
        room_id: String,
        event_id: String,
        on_changes: Function,
    ) -> Result<Timeline, JsError> {
        let handle = self
            .app
            .open_timeline_at_changes(&room_id, &event_id, callback(on_changes))
            .await
            .map_err(js_error)?;
        Ok(Timeline {
            handle: RefCell::new(Some(Rc::new(handle))),
        })
    }

    /// Resolves to the event ID of the message whose thread an event was said in, or to
    /// nothing for what was said in the room itself.
    #[wasm_bindgen(js_name = threadOf)]
    pub async fn thread_of(
        &self,
        room_id: String,
        event_id: String,
    ) -> Result<Option<String>, JsError> {
        self.app
            .thread_of(&room_id, &event_id)
            .await
            .map_err(js_error)
    }

    /// `on_update` receives the message a thread hangs under and the answers in it, as
    /// `TimelineItem[]`.
    #[wasm_bindgen(js_name = openThread)]
    pub async fn open_thread(
        &self,
        room_id: String,
        root_event_id: String,
        on_update: Function,
    ) -> Result<Timeline, JsError> {
        let handle = self
            .app
            .open_thread(&room_id, &root_event_id, callback(on_update))
            .await
            .map_err(js_error)?;
        Ok(Timeline {
            handle: RefCell::new(Some(Rc::new(handle))),
        })
    }

    /// As `openThread`, with `on_changes` as in `openTimelineChanges`.
    #[wasm_bindgen(js_name = openThreadChanges)]
    pub async fn open_thread_changes(
        &self,
        room_id: String,
        root_event_id: String,
        on_changes: Function,
    ) -> Result<Timeline, JsError> {
        let handle = self
            .app
            .open_thread_changes(&room_id, &root_event_id, callback(on_changes))
            .await
            .map_err(js_error)?;
        Ok(Timeline {
            handle: RefCell::new(Some(Rc::new(handle))),
        })
    }

    /// Joins a room by ID; this is also how an invitation is accepted.
    #[wasm_bindgen(js_name = joinRoom)]
    pub async fn join_room(&self, room_id: String) -> Result<(), JsError> {
        self.app.join_room(&room_id).await.map_err(js_error)
    }

    /// Resolves to a `Person`, or null if there is no such user. Rejects on a malformed ID.
    #[wasm_bindgen(js_name = findPerson)]
    pub async fn find_person(&self, user_id: String) -> Result<JsValue, JsError> {
        to_js(&self.app.find_person(&user_id).await.map_err(js_error)?)
    }

    /// Resolves to `Person[]` from the homeserver's user directory.
    #[wasm_bindgen(js_name = searchPeople)]
    pub async fn search_people(&self, query: String, limit: u32) -> Result<JsValue, JsError> {
        to_js(
            &self
                .app
                .search_people(&query, limit)
                .await
                .map_err(js_error)?,
        )
    }

    /// Resolves to `SearchResults`: the messages of a room that say `text` and pass
    /// `filter` (a `SearchFilter`). An unencrypted room is searched by the homeserver, any
    /// other by this device among the messages it holds. `more` is what an earlier answer
    /// gave for the rest of its results.
    #[wasm_bindgen(js_name = searchRoom)]
    pub async fn search_room(
        &self,
        room_id: String,
        text: String,
        filter: JsValue,
        more: Option<String>,
    ) -> Result<JsValue, JsError> {
        let filter: smaltino_core::SearchFilter =
            serde_wasm_bindgen::from_value(filter).map_err(shape_error)?;
        to_js(
            &self
                .app
                .search_room(&room_id, &text, &filter, more.as_deref())
                .await
                .map_err(js_error)?,
        )
    }

    /// Resolves to `SearchAbilities`: what a search can ask beside its words in the room
    /// `room_id`, or with none in all rooms; only what the server applies itself, where the
    /// server searches.
    #[wasm_bindgen(js_name = searchAbilities)]
    pub async fn search_abilities(&self, room_id: Option<String>) -> Result<JsValue, JsError> {
        to_js(
            &self
                .app
                .search_abilities(room_id.as_deref())
                .await
                .map_err(js_error)?,
        )
    }

    /// Loads older messages from the homeserver, so that a search on this device reaches
    /// further back: of the room `room_id`, or with none of every encrypted room.
    #[wasm_bindgen(js_name = searchFurtherBack)]
    pub async fn search_further_back(&self, room_id: Option<String>) -> Result<(), JsError> {
        self.app
            .search_further_back(room_id.as_deref())
            .await
            .map_err(js_error)
    }

    /// The first link in `text` that a preview could be of, as a preview names it (see
    /// `smaltino_core::first_link_written`: none that will be hidden): what a box being written in
    /// keys its preview by.
    #[wasm_bindgen(js_name = firstLink)]
    pub fn first_link(&self, text: &str) -> Option<String> {
        smaltino_core::first_link_written(text)
    }

    /// A `MarkedText`: the words of the box with what is selected hidden, or hidden no more (the
    /// formatting bar's "Spoiler"): see `smaltino_core::hide_selected`.
    #[wasm_bindgen(js_name = hideSelected)]
    pub fn hide_selected(&self, text: &str, start: u32, end: u32) -> Result<JsValue, JsError> {
        to_js(&smaltino_core::hide_selected(text, start, end))
    }

    /// A `PictureForMessage`: what goes of a picture in a message, or as someone's or a room's
    /// own (see `smaltino_core::picture_for_message`). One that cannot go fails as
    /// `PictureRefused`, in words that name it by its `name`, where it has one.
    #[wasm_bindgen(js_name = pictureForMessage)]
    pub fn picture_for_message(
        &self,
        file: &[u8],
        name: Option<String>,
    ) -> Result<JsValue, JsValue> {
        let picture = smaltino_core::picture_for_message(file, name).map_err(named_js_error)?;
        // (Not through what makes JSON of a value: its bytes stay bytes.)
        serde_wasm_bindgen::to_value(&picture).map_err(|e| shape_error(e).into())
    }

    /// Resolves to `LinkPreview | null`: the preview of the first link in `text`, a
    /// message of the room `room_id`, if there is one to show. The homeserver fetches the
    /// page; about a link from an encrypted room it is asked only with `sealed_too`. The
    /// preview's `image` is for `avatar`. `html` is the message's formatting, where it
    /// has any (the `html` of its body): the preview is then of the first link that shows.
    #[wasm_bindgen(js_name = linkPreview)]
    pub async fn link_preview(
        &self,
        room_id: String,
        text: String,
        html: Option<String>,
        sealed_too: bool,
    ) -> Result<JsValue, JsError> {
        to_js(
            &self
                .app
                .link_preview(&room_id, &text, html.as_deref(), sealed_too)
                .await
                .map_err(js_error)?,
        )
    }

    /// Resolves to whether the homeserver makes previews of links, as it says (`m.preview_url`,
    /// Matrix 1.20); true where it says nothing of them. Where it makes none, the box
    /// neither fetches nor offers one.
    #[wasm_bindgen(js_name = previewsAvailable)]
    pub async fn previews_available(&self) -> bool {
        self.app.previews_available().await
    }

    /// Resolves to `LinkPreview | null`: as `linkPreview`, but the homeserver is asked
    /// anew, whatever it answered before: for the user who tries again where it gave none.
    #[wasm_bindgen(js_name = linkPreviewAgain)]
    pub async fn link_preview_again(
        &self,
        room_id: String,
        text: String,
        html: Option<String>,
        sealed_too: bool,
    ) -> Result<JsValue, JsError> {
        to_js(
            &self
                .app
                .link_preview_again(&room_id, &text, html.as_deref(), sealed_too)
                .await
                .map_err(js_error)?,
        )
    }

    /// Resolves to `SearchResults`: the messages that say `text` and pass `filter` (a
    /// `SearchFilter`) in all the rooms of the account. The homeserver is asked about the rooms it can read and no others; this
    /// device searches the rest. `more` is what an earlier answer gave for the rest of the
    /// server's results.
    #[wasm_bindgen(js_name = searchAll)]
    pub async fn search_all(
        &self,
        text: String,
        filter: JsValue,
        more: Option<String>,
    ) -> Result<JsValue, JsError> {
        let filter: smaltino_core::SearchFilter =
            serde_wasm_bindgen::from_value(filter).map_err(shape_error)?;
        to_js(
            &self
                .app
                .search_all(&text, &filter, more.as_deref())
                .await
                .map_err(js_error)?,
        )
    }

    /// Creates a room and resolves to its ID. Inside the space given, if one is: its
    /// members may join it. A `public_room` anyone may join, and the server lists; by the
    /// `address` given, if one is, the part before the colon. What is wrong with that address
    /// is an error named `AddressTaken` or `AddressInvalid`, for the page to say beside it.
    /// See `App::create_room_with`.
    #[wasm_bindgen(js_name = createRoom)]
    pub async fn create_room(
        &self,
        name: Option<String>,
        invite: Vec<String>,
        encrypted: bool,
        space: Option<String>,
        public_room: bool,
        address: Option<String>,
    ) -> Result<String, JsValue> {
        self.app
            .create_room_with(
                name.as_deref(),
                &invite,
                encrypted,
                space.as_deref(),
                public_room,
                address.as_deref(),
            )
            .await
            .map_err(named_js_error)
    }

    /// Creates a space that only those invited may join, and resolves to its ID.
    #[wasm_bindgen(js_name = createSpace)]
    pub async fn create_space(&self, name: String, invite: Vec<String>) -> Result<String, JsError> {
        self.app
            .create_space(&name, &invite)
            .await
            .map_err(js_error)
    }

    /// The spaces the user is in and may put rooms in, by their IDs.
    #[wasm_bindgen(js_name = spacesToAddTo)]
    pub async fn spaces_to_add_to(&self) -> Vec<String> {
        self.app.spaces_to_add_to().await
    }

    /// Resolves to the ID of the direct chat with this person, creating it if needed.
    #[wasm_bindgen(js_name = startDirectChat)]
    pub async fn start_direct_chat(&self, user_id: String) -> Result<String, JsError> {
        self.app.start_direct_chat(&user_id).await.map_err(js_error)
    }

    pub async fn invite(&self, room_id: String, user_id: String) -> Result<(), JsError> {
        self.app.invite(&room_id, &user_id).await.map_err(js_error)
    }

    /// Leaves a room, or declines an invitation to it.
    #[wasm_bindgen(js_name = leaveRoom)]
    pub async fn leave_room(&self, room_id: String) -> Result<(), JsError> {
        self.app.leave_room(&room_id).await.map_err(js_error)
    }

    /// Folds the invitations in the list away, or opens them again: `RoomList` says so, and has
    /// them open again once a new one comes.
    #[wasm_bindgen(js_name = foldInvitations)]
    pub async fn fold_invitations(&self, folded: bool) -> Result<(), JsError> {
        self.app.fold_invitations(folded).await.map_err(js_error)
    }

    /// Resolves to a `matrix.to` link to a room, to give to others.
    #[wasm_bindgen(js_name = roomLink)]
    pub async fn room_link(&self, room_id: String) -> Result<String, JsError> {
        self.app.room_link(&room_id).await.map_err(js_error)
    }

    /// Resolves to the files sent into a room, latest first (`RoomFiles`): some of them,
    /// and `more` to hand back for older ones.
    #[wasm_bindgen(js_name = roomFiles)]
    pub async fn room_files(
        &self,
        room_id: String,
        more: Option<String>,
    ) -> Result<JsValue, JsError> {
        to_js(
            &self
                .app
                .room_files(&room_id, more.as_deref())
                .await
                .map_err(js_error)?,
        )
    }

    /// Resolves to the polls asked in a room, latest first (`RoomPolls`): some of them, and
    /// `more` to hand back for older ones.
    #[wasm_bindgen(js_name = roomPolls)]
    pub async fn room_polls(
        &self,
        room_id: String,
        more: Option<String>,
    ) -> Result<JsValue, JsError> {
        to_js(
            &self
                .app
                .room_polls(&room_id, more.as_deref())
                .await
                .map_err(js_error)?,
        )
    }

    /// Resolves to the bytes of an attachment; `source` comes from a media item.
    pub async fn media(&self, source: String, fresh: bool) -> Result<Vec<u8>, JsError> {
        self.app
            .media_with_refresh(&source, fresh)
            .await
            .map_err(js_error)
    }

    /// Resolves to the bytes of a small square version of an `mxc://` picture.
    pub async fn avatar(&self, mxc_uri: String, size: u32) -> Result<Vec<u8>, JsError> {
        self.app.avatar(&mxc_uri, size).await.map_err(js_error)
    }

    /// Resolves to the user's own `Person`.
    pub async fn profile(&self) -> Result<JsValue, JsError> {
        to_js(&self.app.profile().await.map_err(js_error)?)
    }

    #[wasm_bindgen(js_name = setDisplayName)]
    pub async fn set_display_name(&self, name: String) -> Result<(), JsError> {
        self.app.set_display_name(&name).await.map_err(js_error)
    }

    /// Uploads a picture as the user's avatar and resolves to its `mxc://` URI.
    #[wasm_bindgen(js_name = setAvatar)]
    pub async fn set_avatar(&self, mime: String, bytes: Vec<u8>) -> Result<String, JsError> {
        self.app.set_avatar(&mime, bytes).await.map_err(js_error)
    }

    /// `on_announcement` receives a `Announcement` for every message or invitation that
    /// should be announced to the user from now on.
    #[wasm_bindgen(js_name = subscribeAnnouncements)]
    pub fn subscribe_announcements(&self, on_announcement: Function) -> Subscription {
        Subscription::new(self.app.subscribe_announcements(callback(on_announcement)))
    }

    /// `on_rings` receives the calls the user is being rung for or told of, as `Ring[]`:
    /// those that are on now, and again whenever that changes.
    #[wasm_bindgen(js_name = subscribeRings)]
    pub fn subscribe_rings(&self, on_rings: Function) -> Subscription {
        Subscription::new(self.app.subscribe_rings(callback(on_rings)))
    }

    /// Each call the user was rung for and did not answer: calls `on_missed` with its `Ring`.
    #[wasm_bindgen(js_name = subscribeMissedCalls)]
    pub fn subscribe_missed_calls(&self, on_missed: Function) -> Subscription {
        Subscription::new(self.app.subscribe_missed_calls(callback(on_missed)))
    }

    /// Takes the ring of a room away, as when it is answered, without a word to anyone.
    #[wasm_bindgen(js_name = dismissRing)]
    pub fn dismiss_ring(&self, room_id: &str) {
        self.app.dismiss_ring(room_id);
    }

    /// Declines the ring of a room: it is taken away, and the one who called is told, as are
    /// the user's other devices.
    #[wasm_bindgen(js_name = declineRing)]
    pub async fn decline_ring(&self, room_id: String) -> Result<(), JsError> {
        self.app.decline_ring(&room_id).await.map_err(js_error)
    }

    /// `on_update` receives the people typing in the room, without the user, as `Person[]`.
    #[wasm_bindgen(js_name = subscribeTyping)]
    pub fn subscribe_typing(
        &self,
        room_id: &str,
        on_update: Function,
    ) -> Result<Subscription, JsError> {
        self.app
            .subscribe_typing(room_id, callback(on_update))
            .map(Subscription::new)
            .map_err(js_error)
    }

    /// `on_update` receives what the user may add to the room's conversation (a `Posting`:
    /// whether they may write, and react) now and whenever the room's power levels change.
    #[wasm_bindgen(js_name = subscribePosting)]
    pub fn subscribe_posting(
        &self,
        room_id: &str,
        on_update: Function,
    ) -> Result<Subscription, JsError> {
        self.app
            .subscribe_posting(room_id, callback(on_update))
            .map(Subscription::new)
            .map_err(js_error)
    }

    /// `on_update` receives the people in the room whose identity changed, the user left
    /// out, as `IdentityChange[]`, whenever that changes; nobody is in question until the
    /// first call says otherwise.
    #[wasm_bindgen(js_name = subscribeIdentityChanges)]
    pub fn subscribe_identity_changes(
        &self,
        room_id: &str,
        on_update: Function,
    ) -> Result<Subscription, JsError> {
        self.app
            .subscribe_identity_changes(room_id, callback(on_update))
            .map(Subscription::new)
            .map_err(js_error)
    }

    /// Takes note of someone's new identity: the warning about it goes.
    #[wasm_bindgen(js_name = acceptIdentity)]
    pub async fn accept_identity(&self, user_id: String) -> Result<(), JsError> {
        self.app.accept_identity(&user_id).await.map_err(js_error)
    }

    /// Withdraws the verification of someone whose identity changed after it.
    #[wasm_bindgen(js_name = withdrawVerification)]
    pub async fn withdraw_verification(&self, user_id: String) -> Result<(), JsError> {
        self.app
            .withdraw_verification(&user_id)
            .await
            .map_err(js_error)
    }

    /// `on_update` receives a `RoomDetails` now and whenever the room's name, topic, members
    /// or the user's rights in it change.
    #[wasm_bindgen(js_name = subscribeRoomDetails)]
    pub fn subscribe_room_details(
        &self,
        room_id: &str,
        on_update: Function,
    ) -> Result<Subscription, JsError> {
        self.app
            .subscribe_room_details(room_id, callback(on_update))
            .map(Subscription::new)
            .map_err(js_error)
    }

    /// Gives a room a name, or with an empty one takes its name away.
    /// Gives a room a picture.
    #[wasm_bindgen(js_name = setRoomPicture)]
    pub async fn set_room_picture(
        &self,
        room_id: String,
        mime: String,
        bytes: Vec<u8>,
    ) -> Result<(), JsError> {
        self.app
            .set_room_picture(&room_id, &mime, bytes)
            .await
            .map_err(js_error)
    }

    #[wasm_bindgen(js_name = setRoomName)]
    pub async fn set_room_name(&self, room_id: String, name: String) -> Result<(), JsError> {
        self.app
            .set_room_name(&room_id, &name)
            .await
            .map_err(js_error)
    }

    /// Says what a room is about; an empty topic clears it.
    #[wasm_bindgen(js_name = setRoomTopic)]
    pub async fn set_room_topic(&self, room_id: String, topic: String) -> Result<(), JsError> {
        self.app
            .set_room_topic(&room_id, &topic)
            .await
            .map_err(js_error)
    }

    /// Takes someone out of a room, or takes back their invitation to it.
    #[wasm_bindgen(js_name = removeMember)]
    pub async fn remove_member(&self, room_id: String, user_id: String) -> Result<(), JsError> {
        self.app
            .remove_member(&room_id, &user_id)
            .await
            .map_err(js_error)
    }

    /// Bans someone from a room.
    #[wasm_bindgen(js_name = banMember)]
    pub async fn ban_member(
        &self,
        room_id: String,
        user_id: String,
        reason: Option<String>,
    ) -> Result<(), JsError> {
        self.app
            .ban_member(&room_id, &user_id, reason.as_deref())
            .await
            .map_err(js_error)
    }

    /// Resolves to a `Commanded`: what came of looking for a command such as `/invite`
    /// or `/topic` in what was written in a room.
    #[wasm_bindgen(js_name = runCommand)]
    pub async fn run_command(&self, room_id: String, text: String) -> Result<JsValue, JsError> {
        to_js(
            &self
                .app
                .run_command(&room_id, &text)
                .await
                .map_err(js_error)?,
        )
    }

    /// Resolves to a `Tending`: how the user keeps a room (how much is heard of it null while
    /// this device does not know yet: ask again when `subscribeHearing` tells of the rules).
    pub async fn tending(&self, room_id: String) -> Result<JsValue, JsError> {
        to_js(&self.app.tending(&room_id).await.map_err(js_error)?)
    }

    /// Whether the user may delete what others wrote in a room.
    #[wasm_bindgen(js_name = mayDeleteOthers)]
    pub async fn may_delete_others(&self, room_id: String) -> Result<bool, JsError> {
        self.app.may_delete_others(&room_id).await.map_err(js_error)
    }

    /// Puts a room among the favourites, or takes it out.
    #[wasm_bindgen(js_name = setFavourite)]
    pub async fn set_favourite(&self, room_id: String, favourite: bool) -> Result<(), JsError> {
        self.app
            .set_favourite(&room_id, favourite)
            .await
            .map_err(js_error)
    }

    /// Resolves to the account's picks, or `null` until an account list exists.
    #[wasm_bindgen(js_name = recentEmoji)]
    pub async fn recent_emoji(&self) -> Result<JsValue, JsError> {
        to_js(&self.app.recent_emoji_if_set().await.map_err(js_error)?)
    }

    /// Tells the account that an emoji was picked: it counts once more, on every device.
    #[wasm_bindgen(js_name = emojiPicked)]
    pub async fn emoji_picked(&self, emoji: String) -> Result<(), JsError> {
        self.app.emoji_picked(&emoji).await.map_err(js_error)
    }

    /// Resolves to the rooms the user has left or was banned from (`LeftRoom[]`), as this
    /// device knows them; not those forgotten.
    #[wasm_bindgen(js_name = leftRooms)]
    pub async fn left_rooms(&self) -> Result<JsValue, JsError> {
        to_js(&self.app.left_rooms().await.map_err(js_error)?)
    }

    /// Forgets a room the user is no longer in.
    #[wasm_bindgen(js_name = forgetRoom)]
    pub async fn forget_room(&self, room_id: String) -> Result<(), JsError> {
        self.app.forget_room(&room_id).await.map_err(js_error)
    }

    /// Puts a room aside as of low priority, or takes it back.
    #[wasm_bindgen(js_name = setLowPriority)]
    pub async fn set_low_priority(&self, room_id: String, low: bool) -> Result<(), JsError> {
        self.app
            .set_low_priority(&room_id, low)
            .await
            .map_err(js_error)
    }

    /// Marks a room as unread, or as read.
    #[wasm_bindgen(js_name = markRoomUnread)]
    pub async fn mark_room_unread(&self, room_id: String, unread: bool) -> Result<(), JsError> {
        self.app
            .mark_room_unread(&room_id, unread)
            .await
            .map_err(js_error)
    }

    /// Sends words to a room without its conversation open, and marks it read.
    pub async fn answer(&self, room_id: String, text: String) -> Result<(), JsError> {
        self.app.answer(&room_id, &text).await.map_err(js_error)
    }

    /// Chooses how much of a room the user is told about: `how` is a `Notifying`. Done once
    /// this device has the choice back from the server; rejected if it has not come back in
    /// time.
    #[wasm_bindgen(js_name = setNotifying)]
    pub async fn set_notifying(&self, room_id: String, how: JsValue) -> Result<(), JsError> {
        let how = serde_wasm_bindgen::from_value(how).map_err(|e| JsError::new(&e.to_string()))?;
        self.app
            .set_notifying(&room_id, how)
            .await
            .map_err(js_error)
    }

    /// Removes the room's own choice and returns the inherited notification mode.
    #[wasm_bindgen(js_name = resetNotifying)]
    pub async fn reset_notifying(&self, room_id: String) -> Result<JsValue, JsError> {
        to_js(&self.app.reset_notifying(&room_id).await.map_err(js_error)?)
    }

    /// Hears of a muted room again, as the user's general settings have it (or every
    /// message): resolves to how much is heard of it now, a `Notifying`.
    #[wasm_bindgen(js_name = unmuteRoom)]
    pub async fn unmute_room(&self, room_id: String) -> Result<JsValue, JsError> {
        to_js(&self.app.unmute_room(&room_id).await.map_err(js_error)?)
    }

    /// Slaps someone in a room around a bit with a large trout: see `App::slap`.
    pub async fn slap(&self, room_id: String, user_id: String) -> Result<(), JsError> {
        self.app.slap(&room_id, &user_id).await.map_err(js_error)
    }

    /// Where the account is managed, for one that signs in at its server's own page.
    #[wasm_bindgen(js_name = accountPage)]
    pub async fn account_page(&self) -> Option<String> {
        self.app.account_page().await
    }

    /// Resolves to the account's email addresses, and whether the server lets them be
    /// changed here (`EmailAddresses`).
    #[wasm_bindgen(js_name = emailAddresses)]
    pub async fn email_addresses(&self) -> Result<JsValue, JsValue> {
        Ok(to_js(
            &self.app.email_addresses().await.map_err(account_js_error)?,
        )?)
    }

    /// Has the server mail a code to `address`, to add it to the account; again for the same
    /// address, it mails again.
    #[wasm_bindgen(js_name = sendEmailCode)]
    pub async fn send_email_code(&self, address: String) -> Result<(), JsValue> {
        self.app
            .send_email_code(&address)
            .await
            .map_err(account_js_error)
    }

    /// Puts `address` on the account, after its mail: with the `code` from it, or, without
    /// one, once its link was opened; and the user's `password`.
    #[wasm_bindgen(js_name = addEmail)]
    pub async fn add_email(
        &self,
        address: String,
        code: Option<String>,
        password: String,
    ) -> Result<(), JsValue> {
        self.app
            .add_email(&address, code, &password)
            .await
            .map_err(account_js_error)
    }

    /// Takes `address` off the account.
    #[wasm_bindgen(js_name = removeEmail)]
    pub async fn remove_email(&self, address: String) -> Result<(), JsValue> {
        self.app
            .remove_email(&address)
            .await
            .map_err(account_js_error)
    }

    /// Gives the account a new password, after the one it has now.
    #[wasm_bindgen(js_name = changePassword)]
    pub async fn change_password(&self, old: String, new: String) -> Result<(), JsValue> {
        self.app
            .change_password(&old, &new)
            .await
            .map_err(account_js_error)
    }

    /// Deletes the account for good, after its password; `erase` asks the server to forget
    /// what it sent too.
    #[wasm_bindgen(js_name = deleteAccount)]
    pub async fn delete_account(&self, password: String, erase: bool) -> Result<(), JsValue> {
        self.app
            .delete_account(&password, erase)
            .await
            .map_err(account_js_error)
    }

    /// Reports someone to those who run the homeserver, with why. Resolves to false where the
    /// server does not take reports of people (before Matrix 1.14): the page says so.
    #[wasm_bindgen(js_name = reportPerson)]
    pub async fn report_person(&self, user_id: String, reason: String) -> Result<bool, JsError> {
        self.app
            .report_person(&user_id, &reason)
            .await
            .map_err(js_error)
    }

    /// Reports a whole room to those who run the homeserver, with why.
    #[wasm_bindgen(js_name = reportRoom)]
    pub async fn report_room(&self, room_id: String, reason: String) -> Result<(), JsError> {
        self.app
            .report_room(&room_id, &reason)
            .await
            .map_err(js_error)
    }

    /// Reports an invited room. False means the report succeeded but the decline was not confirmed.
    #[wasm_bindgen(js_name = reportAndDecline)]
    pub async fn report_and_decline(
        &self,
        room_id: String,
        reason: String,
    ) -> Result<bool, JsError> {
        self.app
            .report_and_decline(&room_id, &reason)
            .await
            .map_err(js_error)
    }

    /// Declines an invitation and ignores who sent it.
    #[wasm_bindgen(js_name = declineAndIgnore)]
    pub async fn decline_and_ignore(&self, room_id: String) -> Result<(), JsError> {
        self.app
            .decline_and_ignore(&room_id)
            .await
            .map_err(js_error)
    }

    /// Ignores someone in every room, or stops ignoring them.
    #[wasm_bindgen(js_name = setIgnored)]
    pub async fn set_ignored(&self, user_id: String, ignored: bool) -> Result<(), JsError> {
        self.app
            .set_ignored(&user_id, ignored)
            .await
            .map_err(js_error)
    }

    /// Resolves to `Person[]`: the people the user ignores, by name; to be asked again after
    /// `setIgnored`.
    #[wasm_bindgen(js_name = ignoredPeople)]
    pub async fn ignored_people(&self) -> Result<JsValue, JsError> {
        to_js(&self.app.ignored_people().await.map_err(js_error)?)
    }

    /// `on_update` receives a `RoomSettings` now and whenever the room says something else of
    /// them.
    #[wasm_bindgen(js_name = subscribeRoomSettings)]
    pub fn subscribe_room_settings(
        &self,
        room_id: &str,
        on_update: Function,
    ) -> Result<Subscription, JsError> {
        self.app
            .subscribe_room_settings(room_id, callback(on_update))
            .map(Subscription::new)
            .map_err(js_error)
    }

    /// Resolves to a `RoomSettings`: how a room is run, and what the user may change.
    #[wasm_bindgen(js_name = roomSettings)]
    pub async fn room_settings(&self, room_id: String) -> Result<JsValue, JsError> {
        to_js(&self.app.room_settings(&room_id).await.map_err(js_error)?)
    }

    /// Resolves to a `RoomSources`, for developer mode: a room's version, creator, state and
    /// account data, as JSON.
    #[wasm_bindgen(js_name = roomSources)]
    pub async fn room_sources(&self, room_id: String) -> Result<JsValue, JsError> {
        to_js(&self.app.room_sources(&room_id).await.map_err(js_error)?)
    }

    /// Says who may come into a room: a `Joining`.
    #[wasm_bindgen(js_name = setJoining)]
    pub async fn set_joining(&self, room_id: String, joining: JsValue) -> Result<(), JsError> {
        let joining = serde_wasm_bindgen::from_value(joining).map_err(shape_error)?;
        self.app
            .set_joining(&room_id, joining)
            .await
            .map_err(js_error)
    }

    /// Says who may read what was said in a room before: a `History`.
    #[wasm_bindgen(js_name = setHistory)]
    pub async fn set_history(&self, room_id: String, history: JsValue) -> Result<(), JsError> {
        let history = serde_wasm_bindgen::from_value(history).map_err(shape_error)?;
        self.app
            .set_history(&room_id, history)
            .await
            .map_err(js_error)
    }

    /// Gives a room an address, or takes its address away with none.
    #[wasm_bindgen(js_name = setAddress)]
    pub async fn set_address(
        &self,
        room_id: String,
        address: Option<String>,
    ) -> Result<(), JsError> {
        self.app
            .set_address(&room_id, address.as_deref())
            .await
            .map_err(js_error)
    }

    /// Has the homeserver list a room for anyone to find, or not.
    #[wasm_bindgen(js_name = setListed)]
    pub async fn set_listed(&self, room_id: String, listed: bool) -> Result<(), JsError> {
        self.app
            .set_listed(&room_id, listed)
            .await
            .map_err(js_error)
    }

    /// Switches encryption on in a room, for good.
    #[wasm_bindgen(js_name = encryptRoom)]
    pub async fn encrypt_room(&self, room_id: String) -> Result<(), JsError> {
        self.app.encrypt_room(&room_id).await.map_err(js_error)
    }

    /// Says which role it takes to do each thing in a room: a `Levels`, of which what differs
    /// from `before`, the `Levels` as they were shown, is written.
    #[wasm_bindgen(js_name = setLevels)]
    pub async fn set_levels(
        &self,
        room_id: String,
        before: JsValue,
        levels: JsValue,
    ) -> Result<(), JsError> {
        let before = serde_wasm_bindgen::from_value(before).map_err(shape_error)?;
        let levels = serde_wasm_bindgen::from_value(levels).map_err(shape_error)?;
        self.app
            .set_levels(&room_id, before, levels)
            .await
            .map_err(js_error)
    }

    /// Puts what it takes to do each thing in a room back to what it usually takes. Who has
    /// which role stays.
    #[wasm_bindgen(js_name = resetLevels)]
    pub async fn reset_levels(&self, room_id: String) -> Result<(), JsError> {
        self.app.reset_levels(&room_id).await.map_err(js_error)
    }

    /// Gives someone in a room a role: a `Role`.
    #[wasm_bindgen(js_name = setRole)]
    pub async fn set_role(
        &self,
        room_id: String,
        user_id: String,
        role: JsValue,
    ) -> Result<(), JsError> {
        let role = serde_wasm_bindgen::from_value(role).map_err(shape_error)?;
        self.app
            .set_role(&room_id, &user_id, role)
            .await
            .map_err(js_error)
    }

    /// Resolves to a `Pins`: what a room keeps pinned, and whether the user may change it.
    pub async fn pins(&self, room_id: String) -> Result<JsValue, JsError> {
        to_js(&self.app.pins(&room_id).await.map_err(js_error)?)
    }

    /// Pins a message of a room, or takes it off the pinned ones.
    #[wasm_bindgen(js_name = setPinned)]
    pub async fn set_pinned(
        &self,
        room_id: String,
        event_id: String,
        pinned: bool,
    ) -> Result<(), JsError> {
        self.app
            .set_pinned(&room_id, &event_id, pinned)
            .await
            .map_err(js_error)
    }

    /// Has the homeserver wake this device through a push gateway; `account`, a tag of the
    /// app's own for this account, comes back with every push through it.
    #[wasm_bindgen(js_name = setPusher)]
    pub async fn set_pusher(
        &self,
        gateway: String,
        app_id: String,
        pushkey: String,
        device_name: String,
        language: String,
        account: Option<String>,
    ) -> Result<(), JsError> {
        self.app
            .set_pusher(
                &gateway,
                &app_id,
                &pushkey,
                &device_name,
                &language,
                account.as_deref(),
                false,
            )
            .await
            .map_err(js_error)
    }

    /// Has the homeserver wake this browser through a push gateway, with Web Push, for the
    /// subscription of the browser's push service at `endpoint` with keys `p256dh` and `auth`.
    #[wasm_bindgen(js_name = setWebPusher)]
    #[allow(clippy::too_many_arguments)]
    pub async fn set_web_pusher(
        &self,
        gateway: String,
        app_id: String,
        endpoint: String,
        p256dh: String,
        auth: String,
        device_name: String,
        language: String,
    ) -> Result<(), JsError> {
        self.app
            .set_web_pusher(
                &gateway,
                &app_id,
                &endpoint,
                &p256dh,
                &auth,
                &device_name,
                &language,
            )
            .await
            .map_err(js_error)
    }

    /// Whether the homeserver lists this device's pusher, and so would wake it.
    #[wasm_bindgen(js_name = hasPusher)]
    pub async fn has_pusher(&self, app_id: String, pushkey: String) -> Result<bool, JsError> {
        self.app
            .has_pusher(&app_id, &pushkey)
            .await
            .map_err(js_error)
    }

    /// Stops the homeserver waking this device through that key.
    #[wasm_bindgen(js_name = removePusher)]
    pub async fn remove_pusher(&self, app_id: String, pushkey: String) -> Result<(), JsError> {
        self.app
            .remove_pusher(&app_id, &pushkey)
            .await
            .map_err(js_error)
    }

    /// Resolves to a `LinkTarget`, or null for a link that does not lead into Matrix.
    #[wasm_bindgen(js_name = linkTarget)]
    pub async fn link_target(&self, link: String) -> Result<JsValue, JsError> {
        to_js(&self.app.link_target(&link).await.map_err(js_error)?)
    }

    /// Resolves to a list of `Gif`: moving pictures at Giphy for what is sought, or the
    /// ones much used right now.
    #[wasm_bindgen(js_name = gifSearch)]
    pub async fn gif_search(&self, key: String, sought: String) -> Result<JsValue, JsError> {
        to_js(&self.app.gif_search(&key, &sought).await.map_err(js_error)?)
    }

    /// The bytes of a picture at Giphy.
    #[wasm_bindgen(js_name = gifBytes)]
    pub async fn gif_bytes(&self, url: String) -> Result<Vec<u8>, JsError> {
        self.app.gif_bytes(&url).await.map_err(js_error)
    }

    /// Resolves to a list of `ImagePack`: what can be sent as a sticker in a room.
    #[wasm_bindgen(js_name = imagePacks)]
    pub async fn image_packs(&self, room_id: String) -> Result<JsValue, JsError> {
        to_js(&self.app.image_packs(&room_id).await.map_err(js_error)?)
    }

    /// Resolves to a `Privacy`: what the user tells others (read receipts for everyone,
    /// being seen online).
    pub async fn privacy(&self) -> Result<JsValue, JsError> {
        to_js(&self.app.privacy().await)
    }

    /// Changes what the user tells others (a `Privacy`), on every smaltino device of the
    /// account.
    #[wasm_bindgen(js_name = setPrivacy)]
    pub async fn set_privacy(&self, privacy: JsValue) -> Result<(), JsError> {
        let privacy = serde_wasm_bindgen::from_value(privacy).map_err(shape_error)?;
        self.app.set_privacy(privacy).await.map_err(js_error)
    }

    /// Resolves to a `Presence`, or null where their server will not say.
    #[wasm_bindgen(js_name = presenceOf)]
    pub async fn presence_of(&self, user_id: String) -> Result<JsValue, JsError> {
        to_js(&self.app.presence_of(&user_id).await.map_err(js_error)?)
    }

    /// Resolves to a list of `RoomThread`: the threads of a room, those with the latest
    /// answers first.
    #[wasm_bindgen(js_name = roomThreads)]
    pub async fn room_threads(&self, room_id: String) -> Result<JsValue, JsError> {
        to_js(&self.app.room_threads(&room_id).await.map_err(js_error)?)
    }

    /// Resolves to a list of `ImagePack`: the emoji of one's own (custom emoji) that can be
    /// written in a room, as `:name:`, or reacted with.
    #[wasm_bindgen(js_name = emoticonPacks)]
    pub async fn emoticon_packs(&self, room_id: String) -> Result<JsValue, JsError> {
        to_js(&self.app.emoticon_packs(&room_id).await.map_err(js_error)?)
    }

    #[wasm_bindgen(js_name = emojiPermissions)]
    pub async fn emoji_permissions(&self, room_id: String) -> Result<JsValue, JsError> {
        to_js(
            &self
                .app
                .emoji_permissions(&room_id)
                .await
                .map_err(js_error)?,
        )
    }

    #[wasm_bindgen(js_name = previewEmojiZip)]
    pub async fn preview_emoji_zip(
        &self,
        room_id: String,
        bytes: Vec<u8>,
    ) -> Result<JsValue, JsError> {
        to_js(
            &self
                .app
                .preview_emoji_zip(&room_id, &bytes)
                .await
                .map_err(js_error)?,
        )
    }

    #[wasm_bindgen(js_name = previewEmojiFiles)]
    pub async fn preview_emoji_files(
        &self,
        room_id: String,
        files: JsValue,
    ) -> Result<JsValue, JsError> {
        let files: Vec<EmojiFile> = emoji_input(files)?;
        to_js(
            &self
                .app
                .preview_emoji_files(&room_id, files)
                .await
                .map_err(js_error)?,
        )
    }

    #[wasm_bindgen(js_name = exportEmojiZip)]
    pub async fn export_emoji_zip(
        &self,
        room_id: Option<String>,
        key: String,
    ) -> Result<Vec<u8>, JsValue> {
        self.app
            .export_emoji_zip(room_id.as_deref(), &key)
            .await
            .map_err(named_js_error)
    }

    #[wasm_bindgen(js_name = importEmojiZip)]
    pub async fn import_emoji_zip(
        &self,
        room_id: String,
        pack_name: String,
        bytes: Vec<u8>,
        names: JsValue,
    ) -> Result<u32, JsError> {
        let names: Vec<String> = serde_wasm_bindgen::from_value(names).map_err(shape_error)?;
        self.app
            .import_emoji_zip(&room_id, &pack_name, &bytes, &names)
            .await
            .map_err(js_error)
    }

    #[wasm_bindgen(js_name = importEmojiFiles)]
    pub async fn import_emoji_files(
        &self,
        room_id: String,
        pack_name: String,
        files: JsValue,
        names: JsValue,
    ) -> Result<u32, JsError> {
        let files: Vec<EmojiFile> = emoji_input(files)?;
        let names: Vec<String> = emoji_input(names)?;
        self.app
            .import_emoji_files(&room_id, &pack_name, files, &names)
            .await
            .map_err(js_error)
    }

    /// Resolves to `HeldPacks`: the packs a room holds itself, each with all its pictures
    /// (emoji and stickers alike), for its info, and whether the user may change them.
    #[wasm_bindgen(js_name = roomPacks)]
    pub async fn room_packs(&self, room_id: String) -> Result<JsValue, JsError> {
        to_js(&self.app.room_packs(&room_id).await.map_err(js_error)?)
    }

    /// Makes a pack in a room, as `PackDetails` says, with no pictures yet; resolves to its
    /// key.
    #[wasm_bindgen(js_name = makePack)]
    pub async fn make_pack(&self, room_id: String, details: JsValue) -> Result<String, JsError> {
        let details = serde_wasm_bindgen::from_value(details).map_err(shape_error)?;
        self.app
            .make_pack(&room_id, details)
            .await
            .map_err(js_error)
    }

    /// Uploads a picture to stand for a pack; resolves to its `mxc://` address, for
    /// `PackDetails`.
    #[wasm_bindgen(js_name = uploadPackPicture)]
    pub async fn upload_pack_picture(
        &self,
        room_id: String,
        bytes: Vec<u8>,
    ) -> Result<String, JsError> {
        self.app
            .upload_pack_picture(&room_id, bytes)
            .await
            .map_err(js_error)
    }

    /// Changes what a pack says of itself (`PackDetails`), not its pictures.
    #[wasm_bindgen(js_name = changePack)]
    pub async fn change_pack(
        &self,
        room_id: String,
        key: String,
        details: JsValue,
    ) -> Result<(), JsError> {
        let details = serde_wasm_bindgen::from_value(details).map_err(shape_error)?;
        self.app
            .change_pack(&room_id, &key, details)
            .await
            .map_err(js_error)
    }

    /// Deletes a pack of a room, for everyone.
    #[wasm_bindgen(js_name = deletePack)]
    pub async fn delete_pack(&self, room_id: String, key: String) -> Result<(), JsError> {
        self.app.delete_pack(&room_id, &key).await.map_err(js_error)
    }

    /// Resolves to `LinkedPacks`: the room behind a link with its packs, as far as they can
    /// be seen. Joins nothing.
    #[wasm_bindgen(js_name = packsBehind)]
    pub async fn packs_behind(&self, link: String) -> Result<JsValue, JsError> {
        to_js(&self.app.packs_behind(&link).await.map_err(js_error)?)
    }

    /// Has packs of a room the user is in with them in every room, by their keys
    /// (`string[]`).
    #[wasm_bindgen(js_name = addPacks)]
    pub async fn add_packs(&self, room_id: String, keys: JsValue) -> Result<(), JsError> {
        let keys: Vec<String> = serde_wasm_bindgen::from_value(keys).map_err(shape_error)?;
        self.app.add_packs(&room_id, &keys).await.map_err(js_error)
    }

    /// The name of the server that would be asked for its emoji, by what was typed so far
    /// (`undefined` where that is no server's): asks nothing.
    #[wasm_bindgen(js_name = emojiServer)]
    pub fn emoji_server(&self, typed: &str) -> Option<String> {
        self.app.emoji_server(typed)
    }

    /// Resolves to `ServerEmojiList`: the emoji of a Mastodon server, asked of it.
    #[wasm_bindgen(js_name = serverEmoji)]
    pub async fn server_emoji(&self, server: String) -> Result<JsValue, JsError> {
        to_js(&self.app.server_emoji(&server).await.map_err(js_error)?)
    }

    /// The picture of one of them.
    #[wasm_bindgen(js_name = serverEmojiPicture)]
    pub async fn server_emoji_picture(&self, url: String) -> Result<Vec<u8>, JsError> {
        self.app.server_emoji_picture(&url).await.map_err(js_error)
    }

    /// Takes some of them (`ServerEmoji[]`) along, into a new pack of a room or into one's
    /// own (`undefined`); resolves to `Brought`. `on_progress` is called with a `Bringing` as
    /// it goes; stopped before all pictures are there, it writes nothing, and `stopper.stop()`
    /// says whether it came in time.
    #[wasm_bindgen(js_name = bringServerEmoji)]
    pub async fn bring_server_emoji(
        &self,
        room_id: Option<String>,
        title: String,
        server: String,
        emoji: JsValue,
        stopper: &Stopper,
        on_progress: Function,
    ) -> Result<JsValue, JsError> {
        let emoji = serde_wasm_bindgen::from_value(emoji).map_err(shape_error)?;
        let room = room_id.as_deref();
        let tell = callback(on_progress);
        let brought = self
            .app
            .bring_server_emoji(room, &title, &server, emoji, tell, &stopper.0)
            .await;
        to_js(&brought.map_err(js_error)?)
    }

    /// Resolves to `SignalPack`: the sticker pack behind a link of Signal's, asked of it.
    #[wasm_bindgen(js_name = signalPack)]
    pub async fn signal_pack(&self, link: String) -> Result<JsValue, JsError> {
        to_js(&self.app.signal_pack(&link).await.map_err(js_error)?)
    }

    /// The picture of one of its stickers.
    #[wasm_bindgen(js_name = signalSticker)]
    pub async fn signal_sticker(&self, link: String, id: u32) -> Result<Vec<u8>, JsError> {
        self.app.signal_sticker(&link, id).await.map_err(js_error)
    }

    /// Makes a pack of it, a new one of a room or in one's own (`undefined`); resolves to
    /// `Brought`. `on_progress` and `stopper`: as for `bringServerEmoji`.
    #[wasm_bindgen(js_name = bringSignalPack)]
    pub async fn bring_signal_pack(
        &self,
        room_id: Option<String>,
        title: String,
        link: String,
        stopper: &Stopper,
        on_progress: Function,
    ) -> Result<JsValue, JsError> {
        let room = room_id.as_deref();
        let tell = callback(on_progress);
        let brought = self
            .app
            .bring_signal_pack(room, &title, &link, tell, &stopper.0)
            .await;
        to_js(&brought.map_err(js_error)?)
    }

    /// Uploads a picture into a pack of a room; resolves to the name it got there. A large one
    /// is made smaller first; one that cannot go into a pack is refused (`PictureRefused`), in
    /// words that name it as its `file` is called, where the user knows one.
    #[wasm_bindgen(js_name = addToPack)]
    pub async fn add_to_pack(
        &self,
        room_id: String,
        key: String,
        name: String,
        bytes: Vec<u8>,
        usage: JsValue,
        file: Option<String>,
    ) -> Result<String, JsValue> {
        let usage = serde_wasm_bindgen::from_value(usage).map_err(shape_error)?;
        self.app
            .add_to_pack(&room_id, &key, &name, bytes, usage)
            .await
            .map_err(|e| named_js_error(e.of_file(file)))
    }

    /// As `add_to_pack`, beside the pictures that are there: a name that is taken gets a
    /// number. Resolves to the name it got.
    #[wasm_bindgen(js_name = fillPack)]
    pub async fn fill_pack(
        &self,
        room_id: String,
        key: String,
        name: String,
        bytes: Vec<u8>,
        file: Option<String>,
    ) -> Result<String, JsValue> {
        self.app
            .fill_pack(&room_id, &key, &name, bytes)
            .await
            .map_err(|e| named_js_error(e.of_file(file)))
    }

    /// Uploads a picture, for a pack, called `name`: resolves to what the pack is to hold of it
    /// (a `PackImage`), for `put_in_own_pack`. Made smaller or refused as by `add_to_pack`.
    #[wasm_bindgen(js_name = uploadForPack)]
    pub async fn upload_for_pack(
        &self,
        name: String,
        bytes: Vec<u8>,
        file: Option<String>,
    ) -> Result<JsValue, JsValue> {
        let image = self.app.upload_for_pack(&name, bytes).await;
        Ok(to_js(&image.map_err(|e| named_js_error(e.of_file(file)))?)?)
    }

    /// Puts uploaded pictures (a list of `PackImage`) into the user's own pack.
    #[wasm_bindgen(js_name = putInOwnPack)]
    pub async fn put_in_own_pack(
        &self,
        images: JsValue,
        attribution: Option<String>,
        usage: JsValue,
    ) -> Result<(), JsError> {
        let images: Vec<PackImage> =
            serde_wasm_bindgen::from_value(images).map_err(|e| JsError::new(&e.to_string()))?;
        let usage = serde_wasm_bindgen::from_value(usage).map_err(shape_error)?;
        self.app
            .put_in_own_pack(images, attribution.as_deref(), usage)
            .await
            .map_err(js_error)
    }

    /// Takes a picture out of the user's own pack.
    #[wasm_bindgen(js_name = removeFromOwnPack)]
    pub async fn remove_from_own_pack(&self, name: String) -> Result<(), JsError> {
        self.app.remove_from_own_pack(&name).await.map_err(js_error)
    }

    /// Takes a picture out of a pack of a room.
    #[wasm_bindgen(js_name = removeFromPack)]
    pub async fn remove_from_pack(
        &self,
        room_id: String,
        key: String,
        name: String,
    ) -> Result<(), JsError> {
        self.app
            .remove_from_pack(&room_id, &key, &name)
            .await
            .map_err(js_error)
    }

    /// Has a pack of a room with the user in every room, or only in its own.
    #[wasm_bindgen(js_name = setPackEverywhere)]
    pub async fn set_pack_everywhere(
        &self,
        room_id: String,
        key: String,
        on: bool,
    ) -> Result<(), JsError> {
        self.app
            .set_pack_everywhere(&room_id, &key, on)
            .await
            .map_err(js_error)
    }

    /// Resolves to whether the room directory shows rooms marked for adults, kept with the
    /// account.
    #[wasm_bindgen(js_name = adultRoomsShown)]
    pub async fn adult_rooms_shown(&self) -> bool {
        self.app.adult_rooms_shown().await
    }

    /// Shows rooms marked for adults in the directory, or leaves them out, on every device.
    #[wasm_bindgen(js_name = setAdultRoomsShown)]
    pub async fn set_adult_rooms_shown(&self, shown: bool) -> Result<(), JsError> {
        self.app
            .set_adult_rooms_shown(shown)
            .await
            .map_err(js_error)
    }

    /// Resolves to a list of `PublicRoom`: the rooms a homeserver lists as public.
    #[wasm_bindgen(js_name = publicRooms)]
    pub async fn public_rooms(
        &self,
        sought: Option<String>,
        server: Option<String>,
    ) -> Result<JsValue, JsError> {
        to_js(
            &self
                .app
                .public_rooms(sought.as_deref(), server.as_deref())
                .await
                .map_err(js_error)?,
        )
    }

    /// Resolves to a list of `PublicRoom`: the rooms of a space, joined or not.
    #[wasm_bindgen(js_name = spaceRooms)]
    pub async fn space_rooms(&self, space_id: String) -> Result<JsValue, JsError> {
        to_js(&self.app.space_rooms(&space_id).await.map_err(js_error)?)
    }

    /// Resolves to a `SpaceHome`: what a space holds itself, a part at a time; the next one
    /// with `more` of the one before.
    #[wasm_bindgen(js_name = spaceHome)]
    pub async fn space_home(
        &self,
        space_id: String,
        more: Option<String>,
    ) -> Result<JsValue, JsValue> {
        let home = self.app.space_home(&space_id, more.as_deref()).await;
        Ok(to_js(&home.map_err(account_js_error)?)?)
    }

    /// Lists a room the user is in already in a space, where they may.
    #[wasm_bindgen(js_name = addRoomToSpace)]
    pub async fn add_room_to_space(
        &self,
        space_id: String,
        room_id: String,
    ) -> Result<(), JsValue> {
        self.app
            .add_room_to_space(&space_id, &room_id)
            .await
            .map_err(account_js_error)
    }

    /// Takes a room or a space out of a space, where the user may; it stays as it is.
    #[wasm_bindgen(js_name = removeRoomFromSpace)]
    pub async fn remove_room_from_space(
        &self,
        space_id: String,
        room_id: String,
    ) -> Result<(), JsValue> {
        self.app
            .remove_room_from_space(&space_id, &room_id)
            .await
            .map_err(account_js_error)
    }

    /// Resolves to a `SpaceLeaving`: what leaving a space would mean, and what can be left
    /// along with it.
    #[wasm_bindgen(js_name = spaceLeaving)]
    pub async fn space_leaving(&self, space_id: String) -> Result<JsValue, JsValue> {
        let leaving = self.app.space_leaving(&space_id).await;
        Ok(to_js(&leaving.map_err(account_js_error)?)?)
    }

    /// Leaves a space, and with it exactly the rooms given. Resolves to a `SpaceDeparture`:
    /// which were left, and which could not be.
    #[wasm_bindgen(js_name = leaveSpace)]
    pub async fn leave_space(
        &self,
        space_id: String,
        room_ids: Vec<String>,
    ) -> Result<JsValue, JsValue> {
        let gone = self.app.leave_space(&space_id, &room_ids).await;
        Ok(to_js(&gone.map_err(account_js_error)?)?)
    }

    /// Joins a room by its address or ID, and resolves to its ID.
    pub async fn join(&self, address: String) -> Result<String, JsValue> {
        self.app.join(&address).await.map_err(account_js_error)
    }

    /// What can be told of a room before it is joined, by its address or ID: a `RoomPreview`.
    #[wasm_bindgen(js_name = roomPreview)]
    pub async fn room_preview(&self, address: String) -> Result<JsValue, JsError> {
        to_js(&self.app.room_preview(&address).await.map_err(js_error)?)
    }

    /// What the user hears of across the account: a `Hearing`.
    pub async fn hearing(&self) -> Result<JsValue, JsError> {
        to_js(&self.app.hearing().await.map_err(js_error)?)
    }

    /// `on_change` is told, with a number, whenever a room's pinned messages are to be asked
    /// for anew: another is pinned, or one of them was deleted or corrected, however far back.
    #[wasm_bindgen(js_name = subscribePinChanges)]
    pub fn subscribe_pin_changes(
        &self,
        room_id: &str,
        on_change: Function,
    ) -> Result<Subscription, JsError> {
        self.app
            .subscribe_pin_changes(room_id, callback(on_change))
            .map(Subscription::new)
            .map_err(js_error)
    }

    /// Refresh pinned previews now and after changes to the ignore list.
    #[wasm_bindgen(js_name = subscribePinVisibility)]
    pub fn subscribe_pin_visibility(&self, on_update: Function) -> Subscription {
        Subscription::new(self.app.subscribe_pin_visibility(callback(on_update)))
    }

    /// `on_update` receives what the user hears of across the account (`Hearing`), now and
    /// on every change.
    #[wasm_bindgen(js_name = subscribeHearing)]
    pub async fn subscribe_hearing(&self, on_update: Function) -> Subscription {
        Subscription::new(self.app.subscribe_hearing(callback(on_update)).await)
    }

    /// Chooses what is heard of in conversations of two, or in groups (`how`: a `Notifying`).
    #[wasm_bindgen(js_name = setDefaultHearing)]
    pub async fn set_default_hearing(
        &self,
        one_to_one: bool,
        how: JsValue,
    ) -> Result<JsValue, JsError> {
        let how = serde_wasm_bindgen::from_value(how).map_err(shape_error)?;
        to_js(
            &self
                .app
                .set_default_hearing(one_to_one, how)
                .await
                .map_err(js_error)?,
        )
    }

    /// Whether messages to everyone in a room ("@room") are heard of.
    #[wasm_bindgen(js_name = setRoomMentionsHeard)]
    pub async fn set_room_mentions_heard(&self, on: bool) -> Result<JsValue, JsError> {
        to_js(
            &self
                .app
                .set_room_mentions_heard(on)
                .await
                .map_err(js_error)?,
        )
    }

    /// Whether invitations are heard of.
    #[wasm_bindgen(js_name = setInvitationsHeard)]
    pub async fn set_invitations_heard(&self, on: bool) -> Result<JsValue, JsError> {
        to_js(&self.app.set_invitations_heard(on).await.map_err(js_error)?)
    }

    /// Adds a word that is heard of wherever it is said.
    #[wasm_bindgen(js_name = addKeyword)]
    pub async fn add_keyword(&self, keyword: String) -> Result<JsValue, JsError> {
        to_js(&self.app.add_keyword(&keyword).await.map_err(js_error)?)
    }

    /// Takes a word out of those that are heard of.
    #[wasm_bindgen(js_name = removeKeyword)]
    pub async fn remove_keyword(&self, keyword: String) -> Result<JsValue, JsError> {
        to_js(&self.app.remove_keyword(&keyword).await.map_err(js_error)?)
    }

    /// Lifts a ban.
    #[wasm_bindgen(js_name = unbanMember)]
    pub async fn unban_member(&self, room_id: String, user_id: String) -> Result<(), JsError> {
        self.app
            .unban_member(&room_id, &user_id)
            .await
            .map_err(js_error)
    }

    /// Resolves to a `Standing`: how someone stands to a room, in it or not.
    pub async fn standing(&self, room_id: String, user_id: String) -> Result<JsValue, JsError> {
        to_js(
            &self
                .app
                .standing(&room_id, &user_id)
                .await
                .map_err(js_error)?,
        )
    }

    /// Tells the room that the user is typing, or has stopped.
    #[wasm_bindgen(js_name = setTyping)]
    pub async fn set_typing(&self, room_id: String, typing: bool) -> Result<(), JsError> {
        self.app
            .set_typing(&room_id, typing)
            .await
            .map_err(js_error)
    }

    /// `on_change` receives a `Security`.
    #[wasm_bindgen(js_name = subscribeSecurity)]
    pub fn subscribe_security(&self, on_change: Function) -> Subscription {
        Subscription::new(self.app.subscribe_security(callback(on_change)))
    }

    /// Creates a recovery key and resolves to it, to be shown once for the user to keep.
    #[wasm_bindgen(js_name = newRecoveryKey)]
    pub async fn new_recovery_key(&self) -> Result<String, JsValue> {
        self.app.new_recovery_key().await.map_err(account_js_error)
    }

    /// Verifies this device with the recovery key and unlocks the message history.
    pub async fn recover(&self, recovery_key: String) -> Result<(), JsValue> {
        self.app
            .recover(&recovery_key)
            .await
            .map_err(account_js_error)
    }

    /// Resolves to what signing this device out would cost (a `SignOutRisk`), for the
    /// question asked before it.
    #[wasm_bindgen(js_name = signOutRisk)]
    pub async fn sign_out_risk(&self) -> Result<JsValue, JsError> {
        to_js(&self.app.sign_out_risk().await)
    }

    /// Resolves to whether this is the account's recovery key, without using it.
    #[wasm_bindgen(js_name = checkRecoveryKey)]
    pub async fn check_recovery_key(&self, recovery_key: String) -> Result<bool, JsValue> {
        self.app
            .check_recovery_key(&recovery_key)
            .await
            .map_err(account_js_error)
    }

    /// Begins giving the account a new identity, when nothing is left to prove the old one
    /// with; resolves to what it waits for (an `IdentityReset`).
    #[wasm_bindgen(js_name = resetIdentity)]
    pub async fn reset_identity(&self) -> Result<JsValue, JsValue> {
        Ok(to_js(
            &self.app.reset_identity().await.map_err(account_js_error)?,
        )?)
    }

    /// Finishes a reset of the identity: with the password, or once approved at the server.
    #[wasm_bindgen(js_name = confirmIdentityReset)]
    pub async fn confirm_identity_reset(&self, password: Option<String>) -> Result<(), JsValue> {
        self.app
            .confirm_identity_reset(password)
            .await
            .map_err(account_js_error)
    }

    /// Gives up a reset of the identity that waited.
    #[wasm_bindgen(js_name = cancelIdentityReset)]
    pub async fn cancel_identity_reset(&self) {
        self.app.cancel_identity_reset().await;
    }

    /// Has the server call this device `name`: see `App::name_device`.
    #[wasm_bindgen(js_name = nameDevice)]
    pub async fn name_device(&self, name: String, new: bool) {
        self.app.name_device(&name, new).await;
    }

    /// `on_update` receives the account's devices as `Device[]`, this one first.
    #[wasm_bindgen(js_name = subscribeDevices)]
    pub fn subscribe_devices(&self, on_update: Function) -> Subscription {
        Subscription::new(self.app.subscribe_devices(callback(on_update)))
    }

    /// Offers to verify one of the account's other devices, by a code or the emoji.
    #[wasm_bindgen(js_name = requestVerificationOf)]
    pub async fn request_verification_of(&self, device_id: String) -> Result<(), JsError> {
        self.app
            .request_verification_of(&device_id)
            .await
            .map_err(js_error)
    }

    /// Signs other devices of the account out, all at once; the server wants the account's
    /// password.
    #[wasm_bindgen(js_name = signOutDevices)]
    pub async fn sign_out_devices(
        &self,
        device_ids: Vec<String>,
        password: String,
    ) -> Result<(), JsValue> {
        self.app
            .sign_out_devices(&device_ids, &password)
            .await
            .map_err(account_js_error)
    }

    /// `on_change` receives a `Verification`.
    #[wasm_bindgen(js_name = subscribeVerification)]
    pub fn subscribe_verification(&self, on_change: Function) -> Subscription {
        Subscription::new(self.app.subscribe_verification(callback(on_change)))
    }

    /// Whether this device can scan a code that another one shows: not until the page says
    /// so, and it never does (it has no camera screen), but for a test.
    #[wasm_bindgen(js_name = setScansCodes)]
    pub fn set_scans_codes(&self, can: bool) {
        self.app.set_scans_codes(can);
    }

    /// Asks the account's other devices to verify this one.
    #[wasm_bindgen(js_name = requestVerification)]
    pub async fn request_verification(&self) -> Result<(), JsError> {
        self.app.request_verification().await.map_err(js_error)
    }

    /// Asks another person to verify with this account; the request travels in the direct
    /// chat with them, started if there is none.
    #[wasm_bindgen(js_name = requestVerificationOfPerson)]
    pub async fn request_verification_of_person(&self, user_id: String) -> Result<(), JsError> {
        self.app
            .request_verification_of_person(&user_id)
            .await
            .map_err(js_error)
    }

    /// Accepts another device's request to verify.
    #[wasm_bindgen(js_name = acceptVerification)]
    pub async fn accept_verification(&self) -> Result<(), JsError> {
        self.app.accept_verification().await.map_err(js_error)
    }

    /// With the choice between a code and the emoji on screen: the emoji, on both devices.
    #[wasm_bindgen(js_name = compareEmojiInstead)]
    pub async fn compare_emoji_instead(&self) -> Result<(), JsError> {
        self.app.compare_emoji_instead().await.map_err(js_error)
    }

    /// A QR code scanned to verify with, as the bytes in it. `false`: it has nothing to do
    /// with this, go on scanning. `true`: dealt with, and the stage says how.
    #[wasm_bindgen(js_name = scanVerificationCode)]
    pub async fn scan_verification_code(&self, code: Vec<u8>) -> Result<bool, JsError> {
        self.app
            .scan_verification_code(&code)
            .await
            .map_err(js_error)
    }

    /// The other device says it worked, now that it has scanned the code shown here.
    #[wasm_bindgen(js_name = confirmCodeScanned)]
    pub async fn confirm_code_scanned(&self) -> Result<(), JsError> {
        self.app.confirm_code_scanned().await.map_err(js_error)
    }

    /// The other device does not say so: another one may have scanned the code.
    #[wasm_bindgen(js_name = denyCodeScanned)]
    pub async fn deny_code_scanned(&self) -> Result<(), JsError> {
        self.app.deny_code_scanned().await.map_err(js_error)
    }

    /// The user says both devices show the same.
    #[wasm_bindgen(js_name = confirmVerification)]
    pub async fn confirm_verification(&self) -> Result<(), JsError> {
        self.app.confirm_verification().await.map_err(js_error)
    }

    /// The user says the devices show different things.
    #[wasm_bindgen(js_name = rejectVerification)]
    pub async fn reject_verification(&self) -> Result<(), JsError> {
        self.app.reject_verification().await.map_err(js_error)
    }

    /// Cancels a verification that is going on and clears its outcome.
    #[wasm_bindgen(js_name = endVerification)]
    pub async fn end_verification(&self) {
        self.app.end_verification().await;
    }

    pub async fn logout(&self) -> Result<(), JsError> {
        self.app.logout().await.map_err(js_error)
    }
}

/// This device in a call. `leave()` (or `free()`) ends that.
#[wasm_bindgen]
pub struct Call {
    handle: RefCell<Option<Rc<CallHandle>>>,
}

impl Call {
    fn handle(&self) -> Result<Rc<CallHandle>, JsError> {
        self.handle
            .borrow()
            .clone()
            .ok_or_else(|| JsError::new(&smaltino_core::words::t("this call is over")))
    }
}

#[wasm_bindgen]
impl Call {
    /// Where our own media goes, as a `CallSfu`: the SFU's address and a token for it.
    #[wasm_bindgen(js_name = ownSfu)]
    pub async fn own_sfu(&self) -> Result<JsValue, JsError> {
        let handle = self.handle()?;
        to_js(&handle.own_sfu().await.map_err(js_error)?)
    }

    /// Where the media of a member comes from, as a `CallSfu`, or null if it is on no
    /// SFU that can be got into. `member_id` as in `CallMember`. One that this device may not
    /// use (on plain HTTP elsewhere) fails with an error named `MemberNotSecure`, its message
    /// who and why, for the page to show beside the call (`named_js_error`).
    #[wasm_bindgen(js_name = sfuOf)]
    pub async fn sfu_of(&self, member_id: String) -> Result<JsValue, JsValue> {
        let handle = self.handle()?;
        Ok(to_js(
            &handle.sfu_of(&member_id).await.map_err(named_js_error)?,
        )?)
    }

    /// Tells whom the SFU has besides this device, by the identities they go by there: all of
    /// them, at every change; null while this device is not connected to it itself. Someone
    /// whose membership goes while the SFU has them is waited for (`CallUpdate`, "members").
    #[wasm_bindgen(js_name = atSfu)]
    pub fn at_sfu(&self, identities: Option<Vec<String>>) {
        if let Some(handle) = self.handle.borrow().as_ref() {
            handle.at_sfu(identities);
        }
    }

    /// Raises our hand in the call, or lowers it.
    #[wasm_bindgen(js_name = setHand)]
    pub async fn set_hand(&self, raised: bool) -> Result<(), JsError> {
        let handle = self.handle()?;
        handle.set_hand(raised).await.map_err(js_error)
    }

    /// Shows an emoji to everybody in the call for a moment.
    pub async fn react(&self, emoji: String) -> Result<(), JsError> {
        let handle = self.handle()?;
        handle.react(&emoji).await.map_err(js_error)
    }

    /// Leaves the call; the listener is told when that is done.
    pub fn leave(&self) {
        if let Some(handle) = self.handle.borrow().as_ref() {
            handle.leave();
        }
    }

    /// Lets go of the call, which leaves it too. For when the page is done with it.
    pub fn close(&self) {
        self.handle.borrow_mut().take();
    }
}

/// An open room. `close()` (or `free()`) stops its updates.
#[wasm_bindgen]
pub struct Timeline {
    handle: RefCell<Option<Rc<TimelineHandle>>>,
}

impl Timeline {
    fn handle(&self) -> Result<Rc<TimelineHandle>, JsError> {
        self.handle
            .borrow()
            .clone()
            .ok_or_else(|| JsError::new(&smaltino_core::words::t("this timeline is closed")))
    }
}

#[wasm_bindgen]
impl Timeline {
    #[wasm_bindgen(js_name = sendText)]
    pub async fn send_text(&self, text: String) -> Result<(), JsError> {
        self.handle()?.send_text(&text).await.map_err(js_error)
    }

    /// Sends a text message that points at people. `mentions` is a list of
    /// `{ user_id, text }`, where `text` is what stands for the person in the message.
    /// `preview` is what the sender chose for the preview of its link (an
    /// `OutgoingPreview`), or nothing.
    #[wasm_bindgen(js_name = sendMessage)]
    pub async fn send_message(
        &self,
        text: String,
        mentions: JsValue,
        preview: JsValue,
    ) -> Result<(), JsError> {
        let mentions: Vec<Mention> =
            serde_wasm_bindgen::from_value(mentions).map_err(shape_error)?;
        let preview: Option<OutgoingPreview> =
            serde_wasm_bindgen::from_value(preview).map_err(shape_error)?;
        self.handle()?
            .send_message_with_preview(&text, &mentions, preview.as_ref())
            .await
            .map_err(js_error)
    }

    /// Sends an answer to the message with the given item `id`; `mentions` and `preview`
    /// as in `sendMessage`.
    #[wasm_bindgen(js_name = sendReply)]
    pub async fn send_reply(
        &self,
        to: String,
        text: String,
        mentions: JsValue,
        preview: JsValue,
    ) -> Result<(), JsError> {
        let mentions: Vec<Mention> =
            serde_wasm_bindgen::from_value(mentions).map_err(shape_error)?;
        let preview: Option<OutgoingPreview> =
            serde_wasm_bindgen::from_value(preview).map_err(shape_error)?;
        self.handle()?
            .send_reply_with_preview(&to, &text, &mentions, preview.as_ref())
            .await
            .map_err(js_error)
    }

    /// A `matrix.to` link to a message, to give to others.
    pub async fn permalink(&self, id: String) -> Result<String, JsError> {
        self.handle()?.permalink(&id).await.map_err(js_error)
    }

    /// Resolves to a list of `MessageVersion`: every version of a message, oldest first.
    #[wasm_bindgen(js_name = editHistory)]
    pub async fn edit_history(&self, id: String) -> Result<JsValue, JsError> {
        to_js(&self.handle()?.edit_history(&id).await.map_err(js_error)?)
    }

    /// Resolves to an `EventSource`, for developer mode: a message's source, as the server
    /// sent it and decrypted.
    #[wasm_bindgen(js_name = eventSource)]
    pub async fn event_source(&self, id: String) -> Result<JsValue, JsError> {
        to_js(&self.handle()?.event_source(&id).await.map_err(js_error)?)
    }

    /// Sends a message on to another room the user is in.
    pub async fn forward(&self, id: String, to_room_id: String) -> Result<(), JsError> {
        self.handle()?
            .forward(&id, &to_room_id)
            .await
            .map_err(js_error)
    }

    /// Forwards messages, in the order given, to each of several rooms, side by side, after
    /// `words` of the user's own where those say something; resolves to a `SentTo` for each
    /// room, in the order of `room_ids`, and `on_sent` is called with each as it comes, and with
    /// null once every room has them in its queue: a page closed before that would lose them
    /// (`TimelineHandle::forward_to_rooms_telling`).
    #[wasm_bindgen(js_name = forwardToRooms)]
    pub async fn forward_to_rooms(
        &self,
        ids: Vec<String>,
        room_ids: Vec<String>,
        words: Option<String>,
        on_sent: Function,
    ) -> Result<JsValue, JsError> {
        let queued = callback::<()>(on_sent.clone());
        to_js(
            &self
                .handle()?
                .forward_to_rooms_telling(
                    &ids,
                    &room_ids,
                    words.as_deref(),
                    callback(on_sent),
                    queued,
                )
                .await,
        )
    }

    /// Reports a message to those who run the homeserver.
    pub async fn report(&self, id: String, reason: Option<String>) -> Result<(), JsError> {
        self.handle()?
            .report(&id, reason.as_deref())
            .await
            .map_err(js_error)
    }

    /// Whether the reader has the end of the conversation before them, the page in front:
    /// nothing that comes in then is marked as new.
    pub fn watching(&self, watching: bool) -> Result<(), JsError> {
        self.handle()?.watching(watching);
        Ok(())
    }

    /// Notes that the conversation was read up to this event and is being left.
    #[wasm_bindgen(js_name = markLeftAt)]
    pub async fn mark_left_at(&self, event_id: String) -> Result<(), JsError> {
        self.handle()?
            .mark_left_at(&event_id)
            .await
            .map_err(js_error)
    }

    /// Tries once more to send a message that could not be sent.
    pub async fn retry(&self, id: String) -> Result<(), JsError> {
        self.handle()?.retry(&id).await.map_err(js_error)
    }

    /// Sends a picture of a pack as a sticker.
    #[allow(clippy::too_many_arguments)]
    #[wasm_bindgen(js_name = sendSticker)]
    pub async fn send_sticker(
        &self,
        name: String,
        url: String,
        body: String,
        mime: Option<String>,
        width: Option<u32>,
        height: Option<u32>,
        size: Option<f64>,
    ) -> Result<(), JsError> {
        // A size in bytes comes as a JavaScript number, which holds any real one exactly.
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let size = size
            .filter(|s| s.is_finite() && *s >= 0.0)
            .map(|s| s as u64);
        self.handle()?
            .send_sticker(PackImage {
                name,
                url,
                body,
                mime,
                width,
                height,
                size,
            })
            .await
            .map_err(js_error)
    }

    /// Votes in a poll, for the answers with these IDs; with none, takes the vote back.
    pub async fn vote(&self, id: String, answers: Vec<String>) -> Result<(), JsError> {
        self.handle()?.vote(&id, answers).await.map_err(js_error)
    }

    /// Asks a poll: a question and two to twenty answers; several may be chosen, or who
    /// chose what kept hidden until it has ended.
    #[wasm_bindgen(js_name = sendPoll)]
    pub async fn send_poll(
        &self,
        question: String,
        answers: Vec<String>,
        several: bool,
        hidden: bool,
        reply_to: Option<String>,
    ) -> Result<(), JsError> {
        self.handle()?
            .send_poll_to(&question, &answers, several, hidden, reply_to.as_deref())
            .await
            .map_err(js_error)
    }

    /// Changes the user's own poll before anyone votes or the poll ends. The server is asked
    /// whether anybody has: one that is not reached, or refuses, is told apart
    /// (`account_js_error`), and nothing is changed.
    #[wasm_bindgen(js_name = editPoll)]
    pub async fn edit_poll(
        &self,
        id: String,
        question: String,
        answers: Vec<String>,
        several: bool,
        hidden: bool,
    ) -> Result<(), JsValue> {
        self.handle()?
            .edit_poll(&id, &question, &answers, several, hidden)
            .await
            .map_err(account_js_error)
    }

    /// Sends a place: where the user is (`where_i_am`), or a pin placed on the map; in
    /// degrees, with how far off it may be in metres, described in words or not.
    #[wasm_bindgen(js_name = sendLocation)]
    pub async fn send_location(
        &self,
        latitude: f64,
        longitude: f64,
        uncertainty: Option<f64>,
        description: Option<String>,
        where_i_am: bool,
        reply_to: Option<String>,
    ) -> Result<(), JsError> {
        self.handle()?
            .send_location_to(
                latitude,
                longitude,
                uncertainty,
                description,
                where_i_am,
                reply_to.as_deref(),
            )
            .await
            .map_err(js_error)
    }

    /// Ends a poll.
    #[wasm_bindgen(js_name = endPoll)]
    pub async fn end_poll(&self, id: String) -> Result<(), JsError> {
        self.handle()?.end_poll(&id).await.map_err(js_error)
    }

    /// Replaces the text of one of the user's own messages, or the caption of a file;
    /// `preview` as in `sendMessage` (without one, a preview the message had stays where
    /// its link does).
    pub async fn edit(&self, id: String, text: String, preview: JsValue) -> Result<(), JsError> {
        let preview: Option<OutgoingPreview> =
            serde_wasm_bindgen::from_value(preview).map_err(shape_error)?;
        self.handle()?
            .edit_with_preview(&id, &text, preview.as_ref())
            .await
            .map_err(js_error)
    }

    /// Adds the user's reaction to a message, or takes it back if it is there.
    #[wasm_bindgen(js_name = toggleReaction)]
    pub async fn toggle_reaction(&self, id: String, key: String) -> Result<(), JsError> {
        self.handle()?
            .toggle_reaction(&id, &key)
            .await
            .map_err(js_error)
    }

    /// Toggles a reaction chosen from an emoji pack, with its name.
    #[wasm_bindgen(js_name = toggleCustomReaction)]
    pub async fn toggle_custom_reaction(
        &self,
        id: String,
        key: String,
        shortcode: String,
    ) -> Result<(), JsError> {
        self.handle()?
            .toggle_custom_reaction(&id, &key, &shortcode)
            .await
            .map_err(js_error)
    }

    /// Deletes a message for everyone.
    #[wasm_bindgen(js_name = deleteMessage)]
    pub async fn delete_message(&self, id: String) -> Result<(), JsError> {
        self.handle()?.delete(&id).await.map_err(js_error)
    }

    /// Deletes a sent message with a reason visible to the room, if supplied.
    #[wasm_bindgen(js_name = deleteMessageWithReason)]
    pub async fn delete_message_with_reason(
        &self,
        id: String,
        reason: String,
    ) -> Result<(), JsError> {
        self.handle()?
            .delete_with_reason(&id, Some(&reason))
            .await
            .map_err(js_error)
    }

    /// Sends a picture, a video, sound or any other file. `width` and `height` are in
    /// pixels and `duration` in milliseconds, each if known. The four `thumbnail_*`
    /// together describe a small version, if the page made one. `voice` makes sound a
    /// voice message, with its loudness over time (0 to 1).
    // One call from JavaScript, where the page's wrapper takes them as one object.
    #[allow(clippy::too_many_arguments)]
    #[wasm_bindgen(js_name = sendFile)]
    pub async fn send_file(
        &self,
        filename: String,
        mime: String,
        bytes: Vec<u8>,
        width: Option<u32>,
        height: Option<u32>,
        duration: Option<u32>,
        caption: Option<String>,
        thumbnail_mime: Option<String>,
        thumbnail_bytes: Option<Vec<u8>>,
        thumbnail_width: Option<u32>,
        thumbnail_height: Option<u32>,
        voice: Option<Vec<f32>>,
        reply_to: Option<String>,
    ) -> Result<(), JsError> {
        let thumbnail = match (
            thumbnail_mime,
            thumbnail_bytes,
            thumbnail_width,
            thumbnail_height,
        ) {
            (Some(mime), Some(bytes), Some(width), Some(height)) => Some(Thumbnail {
                mime,
                bytes,
                width,
                height,
            }),
            _ => None,
        };
        self.handle()?
            .send_file_to(
                Attachment {
                    filename,
                    mime,
                    bytes,
                    width,
                    height,
                    duration: duration.map(u64::from),
                    caption,
                    thumbnail,
                    voice,
                },
                reply_to.as_deref(),
            )
            .await
            .map_err(js_error)
    }

    /// Resolves to true when the start of the room has been reached.
    #[wasm_bindgen(js_name = paginateBackwards)]
    pub async fn paginate_backwards(&self, count: u16) -> Result<bool, JsError> {
        self.handle()?
            .paginate_backwards(count)
            .await
            .map_err(js_error)
    }

    /// The event up to which the room was read when it was last left, if that is known.
    #[wasm_bindgen(js_name = leftAt)]
    pub fn left_at(&self) -> Result<Option<String>, JsError> {
        Ok(self.handle()?.left_at())
    }

    /// Has the whole list sent again, as one `reset`: for an `openTimelineChanges` listener
    /// whose list a change did not fit.
    pub fn resend(&self) -> Result<(), JsError> {
        self.handle()?.resend();
        Ok(())
    }

    /// Resolves to true when the latest event has been reached: for a room that was
    /// opened at one of its events.
    #[wasm_bindgen(js_name = paginateForwards)]
    pub async fn paginate_forwards(&self, count: u16) -> Result<bool, JsError> {
        self.handle()?
            .paginate_forwards(count)
            .await
            .map_err(js_error)
    }

    #[wasm_bindgen(js_name = markAsRead)]
    pub async fn mark_as_read(&self) -> Result<(), JsError> {
        self.handle()?.mark_as_read().await.map_err(js_error)
    }

    /// Stops the updates. Calls that are still running finish; later ones are refused.
    pub fn close(&self) {
        self.handle.borrow_mut().take();
    }
}
