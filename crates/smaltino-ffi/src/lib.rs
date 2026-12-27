//! The smaltino core for Kotlin (Android) and Swift (iOS).
//!
//! `UniFFI` generates the foreign-language side from this file. It mirrors `smaltino-web`:
//! objects and calls only, with the view models coming straight from `smaltino-core`. No Matrix
//! logic belongs here.
// The SDK's timeline futures nest deeply.
#![recursion_limit = "256"]

use std::{
    future::Future,
    pin::Pin,
    sync::{Arc, LazyLock, Mutex, PoisonError},
    task::{Context, Poll},
    time::Duration,
};

use smaltino_core::{
    AccountState, Announcement, App, Attachment, Brought, CallHandle, CallSfu, CallUpdate,
    Commanded, Device, EmojiFile, EmojiPermissions, EmojiZipPreview, EventSource, Gif, Hearing,
    HeldPacks, History, IdentityChange, IdentityReset, ImagePack, JoinRequest, Joining, Levels,
    LinkPreview, LinkTarget, LinkedPacks, Mention, MessageVersion, Notifying, OutgoingPreview,
    PackDetails, PackImage, PackUse, Parental, Person, Pins, Posting, Presence, Privacy,
    PublicRoom, QrStep, Ring, RingEnd, Role, RoomDetails, RoomFiles, RoomList, RoomListFilter,
    RoomPolls, RoomPreview, RoomSettings, RoomSources, RoomThread, SearchAbilities, SearchFilter,
    SearchResults, Security, ServerEmoji, ServerEmojiList, Session, SessionKeeper, SignInWays,
    SignOutRisk, SignalPack, SpaceDeparture, SpaceHome, SpaceLeaving, Standing, Status,
    StoreConfig, SyncState, Tending, TimelineChange, TimelineHandle, TimelineItem, Verification,
};
use tokio::{runtime::Runtime, task::JoinHandle};

uniffi::setup_scaffolding!();

/// Runs all of the core's work. The app's threads only ask: an `async` call is a task of
/// this runtime ([`in_runtime`]), and a call that is not `async` enters it for as long as it
/// takes. So every listener is called from one of this runtime's threads, and so is every
/// answer to an `async` call.
///
/// Its threads have a main thread's stack: the SDK's futures nest deeply, and building a
/// timeline takes more than half a megabyte of stack in an unoptimised core, and
/// `open_timeline` about one (measured 2026-12-09). A stack costs memory only as far as it is
/// used.
static RUNTIME: LazyLock<Runtime> = LazyLock::new(|| {
    let mut builder = tokio::runtime::Builder::new_multi_thread();
    builder
        .enable_all()
        .thread_name("smaltino-core")
        .thread_stack_size(8 * 1024 * 1024);
    #[cfg(target_os = "android")]
    builder.on_thread_start(android::stay_with_the_vm);
    builder.build().expect("the tokio runtime starts")
});

/// A call of the core, done as a task of [`RUNTIME`]: the app's thread that asks only waits
/// for the answer. Every `async` function of this file wraps its body in one; a test below
/// sees to that. Without it the first thing in the core that needs tokio panics, because the
/// app's threads are not tokio's.
///
/// So nothing of the core runs on the app's threads, at their priority and on their stacks.
/// A call polled where it was asked ran at the priority of whoever asked, and waited there on
/// locks that sync holds at normal priority: iOS warned of a priority inversion for each such
/// wait (opening a conversation, an invitation, following the theme: 2026-12-19). And Swift
/// runs its `async` code on threads of 512 KiB, which the first room opened in the simulator
/// overflowed (2026-11-20); the runtime's threads have stack enough.
///
/// A call given up half-way (a Kotlin coroutine cancelled: the bindings then drop it) ends its
/// task, which lets go of what it held: timers, connections. (Swift's bindings, as `UniFFI`
/// 0.32 makes them, go on waiting when the task is cancelled: `Stopper` is for them.) The app's own
/// waker is woken by tokio alone, when the task is over, with nothing of the core's held:
/// waking it runs the app's continuation there and then, which may ask for the answer on the
/// spot, and a waker the core's futures held could be woken under a lock that the answer
/// needs (`futures_util`'s `Shared` wakes its waiters with their list locked: on Android the
/// thread waited for itself). The core's futures only ever hold the task's waker.
struct InRuntime<T>(JoinHandle<T>);

fn in_runtime<F>(call: F) -> InRuntime<F::Output>
where
    F: Future + Send + 'static,
    F::Output: Send + 'static,
{
    InRuntime(RUNTIME.spawn(call))
}

impl<T> Future for InRuntime<T> {
    type Output = T;

    fn poll(mut self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<T> {
        Pin::new(&mut self.0)
            .poll(context)
            .map(|ended| match ended {
                Ok(answer) => answer,
                // A panic of the core goes where it went when the call was polled here: to the
                // bindings, which hand it to the app as an error.
                Err(e) if e.is_panic() => std::panic::resume_unwind(e.into_panic()),
                // (Only `drop` ends the task early, and nobody asks after that.)
                Err(e) => unreachable!("a call's task ended early: {e}"),
            })
    }
}

impl<T> Drop for InRuntime<T> {
    fn drop(&mut self) {
        // (Nothing to end once the answer was given.)
        self.0.abort();
    }
}

/// What the core needs from Android before anything else, in one call that the app makes
/// as it starts: `Platform.init(context, log)` in Kotlin.
#[cfg(target_os = "android")]
mod android {
    use jni::{
        EnvUnowned,
        errors::ThrowRuntimeExAndDefault,
        jni_mangle,
        objects::{JClass, JObject, JString},
    };
    use tracing_subscriber::{filter::Targets, layer::SubscriberExt, util::SubscriberInitExt};

    /// What the certificate check last complained of. It speaks through the `log` crate,
    /// which nothing here listened to: its words went nowhere.
    static SAID: std::sync::Mutex<Option<(std::time::Instant, String)>> =
        std::sync::Mutex::new(None);

    /// The check's latest complaint, if it is fresh enough to belong to the failure at hand.
    pub(crate) fn what_android_said() -> Option<String> {
        let said = SAID.lock().ok()?;
        let (when, what) = said.as_ref()?;
        (when.elapsed() < std::time::Duration::from_secs(20)).then(|| what.clone())
    }

    /// Hears what is logged through the `log` crate: passes it on to Android's log with
    /// the rest, and keeps the certificate check's last warning.
    struct Heard;

    impl log::Log for Heard {
        fn enabled(&self, metadata: &log::Metadata<'_>) -> bool {
            metadata.level() <= log::Level::Warn
        }

        fn log(&self, record: &log::Record<'_>) {
            if !self.enabled(record.metadata()) {
                return;
            }
            let text = record.args().to_string();
            tracing::warn!("{}: {text}", record.target());
            if record.target().starts_with("rustls_platform_verifier") {
                // The core's second look at a refusal goes by these words.
                smaltino_core::android_tls::heard(&text);
                if let Ok(mut said) = SAID.lock() {
                    // The first of a failure's lines carries Android's own words.
                    let fresh = said.as_ref().is_some_and(|(when, _)| {
                        when.elapsed() < std::time::Duration::from_secs(2)
                    });
                    if !fresh {
                        *said = Some((std::time::Instant::now(), text));
                    }
                }
            }
        }

        fn flush(&self) {}
    }

    /// - `context`: the app's. On Android the system checks a server's certificate, and
    ///   the HTTP client reaches the system through it. Without it the first TLS connection
    ///   panics.
    /// - `log`: what of the SDK's and the core's log goes to Android's (`adb logcat -s
    ///   smaltino`), as a filter such as `warn,matrix_sdk::event_cache=trace`. Empty, or not
    ///   a filter: warnings and errors.
    #[jni_mangle("net.oele.smaltino.Platform")]
    pub fn init<'caller>(
        mut env: EnvUnowned<'caller>,
        _class: JClass<'caller>,
        context: JObject<'caller>,
        log: JString<'caller>,
    ) {
        env.with_env(|env| {
            let filter = log
                .try_to_string(env)
                .ok()
                .and_then(|filter| filter.parse::<Targets>().ok())
                .filter(|filter| filter.iter().next().is_some())
                .unwrap_or_else(|| Targets::new().with_default(tracing::Level::WARN));
            // A second call finds the log set up already.
            let _ = tracing_subscriber::registry()
                .with(paranoid_android::layer("smaltino"))
                .with(filter)
                .try_init();
            // A panic says what went wrong on standard error, which Android throws
            // away. In a task of the core it ends that task and nothing else, so
            // without this line it would end unseen.
            std::panic::set_hook(Box::new(|panic| tracing::error!("panic: {panic}")));
            if log::set_logger(&Heard).is_ok() {
                log::set_max_level(log::LevelFilter::Warn);
            }
            rustls_platform_verifier::android::init_with_env(env, context)
        })
        .resolve::<ThrowRuntimeExAndDefault>();
    }

    /// Makes the current thread known to the Java VM for as long as it lives. Run by
    /// every thread of the core's runtime as it starts.
    ///
    /// The bindings call the app's Kotlin through JNA, and JNA, left to itself, makes a
    /// thread known to the VM for one call and takes it away again after. It does that
    /// wrongly when one such call leads to another on the same thread: it takes the
    /// thread away under the first call, and the VM stops the app ("attempting to detach
    /// while still running code"). A thread the VM knows already is left alone by JNA.
    /// [`init`] comes first: before it there is no VM to tell.
    pub fn stay_with_the_vm() {
        if let Ok(vm) = jni::JavaVM::singleton() {
            let attached = vm.attach_current_thread(|_| Ok::<(), jni::errors::Error>(()));
            if let Err(e) = attached {
                tracing::warn!("a thread of the core could not be made known to the Java VM: {e}");
            }
        }
    }
}

/// What went wrong, as a message that can be shown to the user. Of a room that was to be
/// made with an address, what was wrong with the address is told apart, for the app to say
/// so beside it (in its own words); so is someone in a call whose SFU may not be used, for
/// the app to say beside the call.
#[derive(Debug, thiserror::Error, uniffi::Error)]
#[uniffi(flat_error)]
pub enum ClientError {
    #[error("{0}")]
    Failed(String),
    /// Another room has the address already.
    #[error("{0}")]
    AddressTaken(String),
    /// The address cannot be one.
    #[error("{0}")]
    AddressInvalid(String),
    /// One of the account's own actions did not reach the server, or its connection broke
    /// off (`account_error`): the app says so in its own words. This is what the core said,
    /// for the log, never for the screen: it names the request's address.
    #[error("{0}")]
    NoConnection(String),
    /// The server refused one of the account's own actions (`account_error`), for a reason
    /// the core has no words of its own for: the app says so in its own words. This is what
    /// the server said in its own words, empty where it said nothing.
    #[error("{0}")]
    Refused(String),
    /// Someone in a call is on an SFU this device may not use, on plain HTTP elsewhere
    /// (`Call::sfu_of`): the call goes on without their sound and pictures, and the app shows
    /// this beside it, the core's words for who and why, until they leave or can be reached.
    #[error("{0}")]
    MemberNotSecure(String),
    /// A pack has more, or larger, pictures than a ZIP of it holds: saving it again would end
    /// the same way.
    #[error("{0}")]
    PackTooLarge(String),
    /// A picture that cannot go into a pack, or with a message: the others chosen with it can.
    #[error("{0}")]
    PictureRefused(String),
    /// A call was not begun, as the identity of somebody verified in the room has changed: the
    /// whole sentence for the app to show, and not as what a call ended with.
    #[error("{0}")]
    CallNotBegun(String),
}

impl From<smaltino_core::Error> for ClientError {
    fn from(error: smaltino_core::Error) -> Self {
        let message = error.message();
        match error {
            smaltino_core::Error::RoomAddressTaken(_) => return Self::AddressTaken(message),
            smaltino_core::Error::RoomAddressInvalid(_) => return Self::AddressInvalid(message),
            smaltino_core::Error::MemberCallNotSecure(_) => return Self::MemberNotSecure(message),
            smaltino_core::Error::PackTooLarge => return Self::PackTooLarge(message),
            smaltino_core::Error::PictureRefused(..) => return Self::PictureRefused(message),
            smaltino_core::Error::CallNotBegun(_) => return Self::CallNotBegun(message),
            _ => {}
        }
        // A refused certificate comes with one word for a reason. What Android itself
        // said about it tells a certificate that was withdrawn from a check that failed.
        #[cfg(target_os = "android")]
        let message = match android::what_android_said() {
            Some(said) if message.contains("certificate") => format!("{message} (Android: {said})"),
            _ => message,
        };
        Self::Failed(message)
    }
}

/// What one of the account's own actions (its password, deleting it, signing its devices out,
/// its email addresses, its recovery), joining a room or changing a poll failed with, as
/// `ClientError::from` makes it, with a server not reached and a refusal told apart (`smaltino_core::Failure`): the app
/// says those in plain words of its own. What the core said of them goes to the log.
// By value, to be handed to `map_err` as it is.
#[allow(clippy::needless_pass_by_value)]
fn account_error(error: smaltino_core::Error) -> ClientError {
    match error.failure() {
        smaltino_core::Failure::NoConnection => {
            let said = error.message();
            tracing::warn!("the server was not reached: {said}");
            ClientError::NoConnection(said)
        }
        smaltino_core::Failure::Refused(words) => {
            tracing::warn!("the server refused: {}", error.message());
            ClientError::Refused(words.unwrap_or_default())
        }
        smaltino_core::Failure::Other => error.into(),
    }
}

/// Receives, at every renewal of a session's tokens, the string to keep in place of what
/// `session` returned before.
#[uniffi::export(with_foreign)]
pub trait SessionListener: Send + Sync {
    fn on_change(&self, session: String);
}

/// Receives each step of a QR sign-in, as it comes.
#[uniffi::export(with_foreign)]
pub trait QrStepListener: Send + Sync {
    fn on_step(&self, step: QrStep);
}

/// Told how far an export has come, as it goes (`smaltino_core::ExportProgress`).
#[uniffi::export(with_foreign)]
pub trait ExportListener: Send + Sync {
    fn on_progress(&self, progress: smaltino_core::ExportProgress);
}

/// Told how far an import of another service's pictures is (`smaltino_core::Bringing`).
#[uniffi::export(with_foreign)]
pub trait BringingListener: Send + Sync {
    fn on_progress(&self, progress: smaltino_core::Bringing);
}

/// Stops a call that takes long and was given this, for an app whose bindings do not
/// (`InRuntime`): see `smaltino_core::Stopper`.
#[derive(uniffi::Object)]
pub struct Stopper(smaltino_core::Stopper);

#[uniffi::export]
impl Stopper {
    #[uniffi::constructor]
    pub fn new() -> Arc<Self> {
        Arc::new(Self(smaltino_core::Stopper::default()))
    }

    /// False where it comes too late: the call goes on to its end then.
    pub fn stop(&self) -> bool {
        self.0.stop()
    }
}

/// Told how sending went in each room, as each one's outcome comes (`smaltino_core::SentTo`).
#[uniffi::export(with_foreign)]
pub trait SentToListener: Send + Sync {
    fn on_sent(&self, sent: smaltino_core::SentTo);
}

/// One QR sign-in, from either side: see `smaltino_core::QrLogin`.
#[derive(uniffi::Object)]
pub struct QrLogin(smaltino_core::QrLogin);

#[uniffi::export]
impl QrLogin {
    #[uniffi::constructor]
    pub fn new() -> Arc<Self> {
        Arc::new(Self(smaltino_core::QrLogin::new()))
    }

    /// The two digits the other device shows, typed in here.
    pub async fn enter_check_code(self: Arc<Self>, typed: String) -> Result<(), ClientError> {
        in_runtime(async move { Ok(self.0.enter_check_code(&typed).await?) }).await
    }

    /// The page to approve the new device at has been opened.
    pub async fn approval_opened(self: Arc<Self>) -> Result<(), ClientError> {
        in_runtime(async move { Ok(self.0.approval_opened().await?) }).await
    }

    /// Gives up, where the other device can still be told so.
    pub async fn cancel(self: Arc<Self>) {
        in_runtime(async move { self.0.cancel().await }).await;
    }

    /// Has the session of the new device this signs in renew its tokens as one that
    /// another process uses too, kept by `keeper`: see `Client.restore_shared`. Asked
    /// before `sign_in_showing` or `sign_in_scanned`.
    pub fn share_renewals(&self, keeper: Arc<dyn SessionKeeper>) {
        self.0.share_renewals(keeper);
    }

    /// As a new device that shows a code: signs in at `homeserver`.
    pub async fn sign_in_showing(
        self: Arc<Self>,
        store_dir: String,
        store_key: Option<Vec<u8>>,
        homeserver: String,
        home: String,
        listener: Arc<dyn QrStepListener>,
    ) -> Result<Arc<Client>, ClientError> {
        in_runtime(async move {
            let store = StoreConfig {
                base: store_dir,
                key: store_key,
            };
            let told: smaltino_core::Callback<QrStep> =
                Box::new(move |step| listener.on_step(step));
            let app = self
                .0
                .sign_in_showing(&store, &homeserver, &home, true, told)
                .await?;
            Ok(Arc::new(Client { app }))
        })
        .await
    }

    /// As a new device that has scanned a code: signs in at the server the code names.
    pub async fn sign_in_scanned(
        self: Arc<Self>,
        store_dir: String,
        store_key: Option<Vec<u8>>,
        code: Vec<u8>,
        home: String,
        listener: Arc<dyn QrStepListener>,
    ) -> Result<Arc<Client>, ClientError> {
        in_runtime(async move {
            let store = StoreConfig {
                base: store_dir,
                key: store_key,
            };
            let told: smaltino_core::Callback<QrStep> =
                Box::new(move |step| listener.on_step(step));
            let app = self
                .0
                .sign_in_scanned(&store, &code, &home, true, told)
                .await?;
            Ok(Arc::new(Client { app }))
        })
        .await
    }
}

/// How one can sign in at a server.
/// A voice message as it is sent: Opus in an Ogg file (`audio/ogg`), and how long it lasts.
#[derive(uniffi::Record)]
pub struct VoiceMessage {
    pub ogg: Vec<u8>,
    pub millis: u64,
}

/// Makes a voice message of what an Apple device recorded: Opus, which it encodes itself,
/// in a file of its own kind (Core Audio Format), which no other Matrix app reads. The
/// packets are put into an Ogg file as they are (`smaltino-sound`). Android writes that
/// file itself and has no use for this.
// (UniFFI hands over what it owns.)
#[allow(clippy::needless_pass_by_value)]
#[uniffi::export]
pub fn voice_message(recording: Vec<u8>) -> Result<VoiceMessage, ClientError> {
    let voice = smaltino_sound::voice_of_caf(&recording)
        .map_err(|why| ClientError::Failed(why.to_string()))?;
    Ok(VoiceMessage {
        ogg: voice.ogg,
        millis: voice.millis,
    })
}

/// What goes of a picture in a message, or as someone's or a room's own: see
/// `smaltino_core::picture_for_message`. One that cannot go is refused (`PictureRefused`), in
/// words that name it by its `name`, where it has one. Takes a while for a large picture whose
/// file is damaged: never called on the main thread.
#[allow(clippy::needless_pass_by_value)]
#[uniffi::export(default(name = None))]
pub fn picture_for_message(
    file: Vec<u8>,
    name: Option<String>,
) -> Result<smaltino_core::PictureForMessage, ClientError> {
    Ok(smaltino_core::picture_for_message(&file, name)?)
}

/// The words of the language the app speaks, for what the core says itself (why something
/// could not be done, and the like): the app's table of that language, by English wording,
/// as it reads it (web/src/i18n); empty for English. Called as the app starts, before the
/// core says anything, and again when the user chooses another language. See
/// `smaltino_core::words`.
// (UniFFI hands over what it owns, as a map of its own kind: no other hasher.)
#[allow(clippy::needless_pass_by_value, clippy::implicit_hasher)]
#[uniffi::export]
pub fn use_words(words: std::collections::HashMap<String, String>) {
    smaltino_core::use_words(words);
}

/// For the apps' tests: the room lists asked for from now on start with `rooms` rooms and
/// add as many each time more are asked for; 0 for the usual two hundred again. See
/// `smaltino_core::set_room_page`.
#[uniffi::export]
pub fn set_room_page(rooms: u32) {
    smaltino_core::set_room_page(usize::try_from(rooms).unwrap_or(usize::MAX));
}

/// Whether this build may use plain HTTP with servers that are not on the device: `true` in
/// development and test builds (Android's debug build, iOS's Debug configuration), which are
/// tried against the lab servers; never called with it in a released one. Called as the app
/// and each of its extensions start, before their first client: see
/// `smaltino_core::allow_plain_http`.
#[uniffi::export]
pub fn allow_plain_http(allowed: bool) {
    smaltino_core::allow_plain_http(allowed);
}

/// What is typed as a new room's address, made into one as it is typed: see
/// `smaltino_core::room_address_part`.
// (UniFFI hands over what it owns.)
#[allow(clippy::needless_pass_by_value)]
#[uniffi::export]
pub fn room_address_part(typed: String) -> String {
    smaltino_core::room_address_part(&typed)
}

/// The first link in `text`, which is being written, that a preview could be of, as a preview
/// names it (`smaltino_core::first_link_written`: none that will be hidden). What a box being
/// written in keys its preview by.
#[allow(clippy::needless_pass_by_value)]
#[uniffi::export]
pub fn first_link(text: String) -> Option<String> {
    smaltino_core::first_link_written(&text)
}

/// The words of the box with what is selected hidden, or hidden no more (the formatting bar's
/// "Spoiler"): see `smaltino_core::hide_selected`. The places are counted in units of UTF-16.
#[allow(clippy::needless_pass_by_value)]
#[uniffi::export]
pub fn hide_selected(text: String, start: u32, end: u32) -> smaltino_core::MarkedText {
    smaltino_core::hide_selected(&text, start, end)
}

/// The address proposed for a new public room of this name, the part before the colon:
/// see `smaltino_core::room_address_proposal`.
#[allow(clippy::needless_pass_by_value)]
#[uniffi::export]
pub fn room_address_proposal(name: String) -> String {
    smaltino_core::room_address_proposal(&name)
}

/// Why something was not sent, told from the core's message of it (a `ClientError`'s), and
/// the server's words in it where it refused: see `smaltino_core::NotSent::of_message`. What
/// the apps say when an answer from a notification did not go out.
#[allow(clippy::needless_pass_by_value)]
#[uniffi::export]
pub fn not_sent_of(said: String) -> smaltino_core::NotSentSaid {
    smaltino_core::NotSent::of_message(&said)
}

/// Names the app in every request the core makes, as its User-Agent, so that a server's
/// log tells it from other apps: `build` is the app's own build number (Android's
/// `versionCode`, iOS's `CFBundleVersion`), `system` the version of the system it runs on
/// (Android's `Build.VERSION.RELEASE`, iOS's `systemVersion`). Called once as the app starts,
/// before anything else of the core. Returns that User-Agent (`smaltino/1351 (Android 15)`),
/// for the app's own requests that do not go through the core.
// (UniFFI hands over what it owns.)
#[allow(clippy::needless_pass_by_value)]
#[uniffi::export]
pub fn name_the_app(build: String, system: String) -> String {
    smaltino_core::name_the_app(&build, &system, None);
    smaltino_core::user_agent()
}

/// What became of the ring `event_id` in `room_id`, for the user of `session` (what brings the
/// account back, as the app keeps it): the homeserver is asked every second until the one who
/// called gave up, the user answered it or declined it on a device of theirs, or `within` is
/// up (`Unknown`, as for anything that fails). For a ring on iOS's own call screen (the iOS
/// app's `SystemCalls.swift`), which is to end though the core has not heard the ring: an app
/// that iOS started for it hears only what its sync brings, and of one answered elsewhere
/// before that, nothing. Only the access token is used: no store is opened (`ring_end.rs`).
#[uniffi::export]
pub async fn ring_end_for(
    session: String,
    room_id: String,
    event_id: String,
    within: Duration,
) -> RingEnd {
    in_runtime(async move {
        match Session::from_json(&session) {
            Ok(session) => smaltino_core::ring_end(&session, &room_id, &event_id, within).await,
            Err(e) => {
                tracing::warn!("what was kept is not a session: {e}");
                RingEnd::Unknown
            }
        }
    })
    .await
}

#[uniffi::export]
pub async fn sign_in_ways(homeserver: String) -> Result<SignInWays, ClientError> {
    in_runtime(async move { Ok(smaltino_core::sign_in_ways(&homeserver).await?) }).await
}

/// Begins a sign-in at the server's own page: see `App::begin_oauth`. `comes_back_to` is
/// an address that only this app opens, `home` where the app is at home on the web.
#[uniffi::export]
pub async fn begin_oauth(
    store_dir: String,
    store_key: Option<Vec<u8>>,
    homeserver: String,
    comes_back_to: String,
    home: String,
) -> Result<Arc<OAuthSignIn>, ClientError> {
    in_runtime(async move {
        let store = StoreConfig {
            base: store_dir,
            key: store_key,
        };
        let begun = App::begin_oauth(&store, &homeserver, &comes_back_to, &home, true).await?;
        Ok(Arc::new(OAuthSignIn(Mutex::new(Some(begun)))))
    })
    .await
}

/// Begins making an account at the server's own page: see `App::begin_signup`. What it is
/// given, and what comes after, are as with `begin_oauth`.
#[uniffi::export]
pub async fn begin_signup(
    store_dir: String,
    store_key: Option<Vec<u8>>,
    homeserver: String,
    comes_back_to: String,
    home: String,
) -> Result<Arc<OAuthSignIn>, ClientError> {
    in_runtime(async move {
        let store = StoreConfig {
            base: store_dir,
            key: store_key,
        };
        let begun = App::begin_signup(&store, &homeserver, &comes_back_to, &home, true).await?;
        Ok(Arc::new(OAuthSignIn(Mutex::new(Some(begun)))))
    })
    .await
}

/// Begins a sign-in the older way through a browser (single sign-on): see `App::begin_sso`.
#[uniffi::export]
pub async fn begin_sso(
    store_dir: String,
    store_key: Option<Vec<u8>>,
    homeserver: String,
    comes_back_to: String,
    device_name: String,
) -> Result<Arc<OAuthSignIn>, ClientError> {
    in_runtime(async move {
        let store = StoreConfig {
            base: store_dir,
            key: store_key,
        };
        let begun = App::begin_sso(&store, &homeserver, &comes_back_to, &device_name).await?;
        Ok(Arc::new(OAuthSignIn(Mutex::new(Some(begun)))))
    })
    .await
}

/// Begins signing in again at the server's own page as the device of `session` (the string
/// `session` returned), whose sign-in the server ended but kept: see `App::begin_oauth_again`.
/// `store_key` and `store_dir` as for `Client.restore`.
#[uniffi::export]
pub async fn begin_oauth_again(
    session: String,
    store_key: Option<Vec<u8>>,
    store_dir: Option<String>,
    comes_back_to: String,
    home: String,
) -> Result<Arc<OAuthSignIn>, ClientError> {
    in_runtime(async move {
        let session = kept_session(&session, store_dir)?;
        let begun =
            App::begin_oauth_again(session, store_key.as_deref(), &comes_back_to, &home, true)
                .await?;
        Ok(Arc::new(OAuthSignIn(Mutex::new(Some(begun)))))
    })
    .await
}

/// The same the older way (single sign-on): see `App::begin_sso_again`.
#[uniffi::export]
pub async fn begin_sso_again(
    session: String,
    store_key: Option<Vec<u8>>,
    store_dir: Option<String>,
    comes_back_to: String,
) -> Result<Arc<OAuthSignIn>, ClientError> {
    in_runtime(async move {
        let session = kept_session(&session, store_dir)?;
        let begun = App::begin_sso_again(session, store_key.as_deref(), &comes_back_to).await?;
        Ok(Arc::new(OAuthSignIn(Mutex::new(Some(begun)))))
    })
    .await
}

/// A session as kept, with its store looked for below `store_dir` where that is given (see
/// `Client.restore`).
fn kept_session(session: &str, store_dir: Option<String>) -> Result<Session, ClientError> {
    let session = Session::from_json(session)?;
    Ok(match store_dir {
        Some(base) => session.below(&base),
        None => session,
    })
}

/// A sign-in at the server's own page that has begun.
#[derive(uniffi::Object)]
pub struct OAuthSignIn(Mutex<Option<smaltino_core::OAuthSignIn>>);

#[uniffi::export]
impl OAuthSignIn {
    /// The address to show in a browser.
    pub fn url(&self) -> Result<String, ClientError> {
        let begun = self
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        Ok(begun
            .as_ref()
            .ok_or(smaltino_core::Error::NotSignedIn)?
            .url()
            .to_owned())
    }

    /// Has the session this sign-in makes renew its tokens as one that another process
    /// uses too, kept by `keeper`: see `Client.restore_shared`. Asked before `finish`.
    pub fn share_renewals(&self, keeper: Arc<dyn SessionKeeper>) {
        if let Some(begun) = self
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .as_mut()
        {
            begun.share_renewals(keeper);
        }
    }

    /// Whether `came_back_with` is the answer to this sign-in: see
    /// `smaltino_core::OAuthSignIn::answers`. Anything else that arrives at the app's
    /// address is passed over, and the sign-in goes on waiting.
    #[allow(clippy::needless_pass_by_value)] // (uniffi hands over owned strings)
    pub fn answers(&self, came_back_with: String) -> bool {
        self.0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .as_ref()
            .is_some_and(|begun| begun.answers(&came_back_with))
    }

    /// Completes the sign-in with the address the browser came back with. One that is not
    /// its answer fails, and leaves the sign-in waiting for its answer.
    pub async fn finish(
        self: Arc<Self>,
        came_back_with: String,
    ) -> Result<Arc<Client>, ClientError> {
        in_runtime(async move {
            let begun = {
                let mut begun = self
                    .0
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                if !begun
                    .as_ref()
                    .is_some_and(|begun| begun.answers(&came_back_with))
                {
                    return Err(if begun.is_some() {
                        smaltino_core::Error::NotTheAnswer
                    } else {
                        smaltino_core::Error::NotSignedIn
                    }
                    .into());
                }
                begun.take()
            };
            let begun = begun.ok_or(smaltino_core::Error::NotSignedIn)?;
            let app = begun.finish(&came_back_with).await?;
            Ok(Arc::new(Client { app }))
        })
        .await
    }
}

/// Receives those asking to join a room, now and whenever that changes.
#[uniffi::export(with_foreign)]
pub trait JoinRequestsListener: Send + Sync {
    fn on_update(&self, requests: Vec<JoinRequest>);
}

/// Receives a new revision whenever pinned previews need checking against the ignore list.
#[uniffi::export(with_foreign)]
pub trait PinVisibilityListener: Send + Sync {
    fn on_update(&self, revision: u32);
}

/// Told whenever a room's pinned messages are to be asked for anew, with a number of its own.
#[uniffi::export(with_foreign)]
pub trait PinChangesListener: Send + Sync {
    fn on_change(&self, number: u32);
}

/// Receives what the user hears of across the account, now and on every change.
#[uniffi::export(with_foreign)]
pub trait HearingListener: Send + Sync {
    fn on_update(&self, hearing: Hearing);
}

/// Receives how the user wants pictures, now and on every change.
#[uniffi::export(with_foreign)]
pub trait PictureRulesListener: Send + Sync {
    fn on_update(&self, rules: smaltino_core::PictureRules);
}

/// Receives the theme chosen for the account.
#[uniffi::export(with_foreign)]
pub trait ThemeChoiceListener: Send + Sync {
    fn on_change(&self, choice: smaltino_core::ThemeChoice);
}

/// Receives the user's own lists of conversations.
#[uniffi::export(with_foreign)]
pub trait OwnListsListener: Send + Sync {
    fn on_change(&self, lists: Vec<smaltino_core::OwnList>);
}

/// Receives the Matrix IDs of those whose profile (and so perhaps their status) changed.
#[uniffi::export(with_foreign)]
pub trait ProfileChangesListener: Send + Sync {
    fn on_change(&self, users: Vec<String>);
}

/// Receives the sync state now and on every change.
#[uniffi::export(with_foreign)]
pub trait SyncStateListener: Send + Sync {
    fn on_change(&self, state: SyncState);
}

/// Receives what the server lets the account do (locked, suspended), now and on every change.
#[uniffi::export(with_foreign)]
pub trait AccountStateListener: Send + Sync {
    fn on_change(&self, state: AccountState);
}

/// Receives, now and on every change, whether the app is catching up with the server.
#[uniffi::export(with_foreign)]
pub trait CatchingUpListener: Send + Sync {
    fn on_change(&self, catching_up: bool);
}

/// Receives the security state now and on every change.
#[uniffi::export(with_foreign)]
pub trait SecurityListener: Send + Sync {
    fn on_change(&self, security: Security);
}

/// Receives the stage of the device verification now and on every change.
#[uniffi::export(with_foreign)]
pub trait VerificationListener: Send + Sync {
    fn on_change(&self, verification: Verification);
}

/// Receives the whole room list, most recently active first, now and on every change.
#[uniffi::export(with_foreign)]
pub trait RoomListListener: Send + Sync {
    fn on_update(&self, list: RoomList);
}

/// Receives all loaded items of an open room, oldest first, now and on every change.
///
/// For tests, and whatever else wants the whole list every time: the conversation on
/// screen is for `TimelineChangeListener`.
#[uniffi::export(with_foreign)]
pub trait TimelineListener: Send + Sync {
    fn on_update(&self, items: Vec<TimelineItem>);
}

/// Receives what changed in an open room, for the conversation on screen: all loaded items
/// at first, oldest first, as one `TimelineChange.Reset`; then, on every change, the changes
/// that turn the list it has into the new one, to be made in order, each to the list as the
/// one before left it (see `TimelineChange`). Items no change names are as they were: the
/// app keeps its objects for them, and nothing has to compare or draw them again. Not
/// called where nothing changed. A change that does not fit the list (an `at` beyond its
/// end) should never come: `Timeline.resend` has the whole list sent again.
#[uniffi::export(with_foreign)]
pub trait TimelineChangeListener: Send + Sync {
    fn on_changes(&self, changes: Vec<TimelineChange>);
}

/// Receives every message or invitation that should be announced to the user.
#[uniffi::export(with_foreign)]
pub trait AnnouncementListener: Send + Sync {
    fn on_announcement(&self, announcement: Announcement);
}

/// Receives the calls the user is being rung for or told of, whenever that changes.
#[uniffi::export(with_foreign)]
pub trait RingListener: Send + Sync {
    fn on_rings(&self, rings: Vec<Ring>);
}

/// Receives each call the user was rung for and did not answer.
#[uniffi::export(with_foreign)]
pub trait MissedCallListener: Send + Sync {
    fn on_missed(&self, ring: Ring);
}

/// Receives the people typing in a room, without the user, whenever that changes.
#[uniffi::export(with_foreign)]
pub trait TypingListener: Send + Sync {
    fn on_update(&self, people: Vec<Person>);
}

/// Receives the people in a room whose identity changed, the user left out, whenever that
/// changes; nobody is in question until the first call says otherwise.
#[uniffi::export(with_foreign)]
pub trait IdentityChangesListener: Send + Sync {
    fn on_update(&self, changed: Vec<IdentityChange>);
}

/// Receives what happens in a call this device is in: its standing, who is in it, the
/// keys media is encrypted with, and its end.
#[uniffi::export(with_foreign)]
pub trait CallListener: Send + Sync {
    fn on_update(&self, update: CallUpdate);
}

/// Receives a room's settings now and whenever they change.
#[uniffi::export(with_foreign)]
pub trait RoomSettingsListener: Send + Sync {
    fn on_update(&self, settings: RoomSettings);
}

/// Receives a room's details now and whenever they change.
#[uniffi::export(with_foreign)]
pub trait RoomDetailsListener: Send + Sync {
    fn on_update(&self, details: RoomDetails);
}

/// Receives what the user may add to a room's conversation, now and whenever it changes.
#[uniffi::export(with_foreign)]
pub trait PostingListener: Send + Sync {
    fn on_update(&self, posting: Posting);
}

/// Receives the account's devices, this one first, now and on every change.
#[uniffi::export(with_foreign)]
pub trait DevicesListener: Send + Sync {
    fn on_update(&self, devices: Vec<Device>);
}

/// A running stream of calls to a listener. `cancel()` stops it; so does letting go of it.
#[derive(uniffi::Object)]
pub struct Subscription(Mutex<Option<smaltino_core::Subscription>>);

impl Subscription {
    fn new(inner: smaltino_core::Subscription) -> Arc<Self> {
        Arc::new(Self(Mutex::new(Some(inner))))
    }
}

#[uniffi::export]
impl Subscription {
    pub fn cancel(&self) {
        self.0.lock().unwrap_or_else(PoisonError::into_inner).take();
    }
}

/// The room list being kept up to date. `cancel()` stops it; so does letting go of it.
#[derive(uniffi::Object)]
pub struct RoomListSubscription(Mutex<Option<smaltino_core::RoomListHandle>>);

#[uniffi::export]
impl RoomListSubscription {
    /// Narrows the list down to the rooms whose name contains `text`; an empty text brings
    /// the whole list back.
    // A string from the foreign side arrives owned.
    #[allow(clippy::needless_pass_by_value)]
    pub fn find(&self, text: String) {
        if let Some(list) = &*self.0.lock().unwrap_or_else(PoisonError::into_inner) {
            list.find(&text);
        }
    }

    pub fn set_filter(&self, filters: Vec<RoomListFilter>, room_ids: Option<Vec<String>>) {
        if let Some(list) = &*self.0.lock().unwrap_or_else(PoisonError::into_inner) {
            list.set_filter(filters, room_ids);
        }
    }

    /// Adds the next rooms to the list, if there are any.
    pub fn show_more(&self) {
        if let Some(list) = &*self.0.lock().unwrap_or_else(PoisonError::into_inner) {
            list.show_more();
        }
    }

    pub fn cancel(&self) {
        self.0.lock().unwrap_or_else(PoisonError::into_inner).take();
    }
}

/// One signed-in device.
#[derive(uniffi::Object)]
pub struct Client {
    app: App,
}

#[uniffi::export]
impl Client {
    /// Signs in with a password as a new device. `store_dir` is a directory private to the
    /// app; the device's keys and cache go into a new directory below it, encrypted with
    /// `store_key` (32 random bytes) when there is one.
    #[uniffi::constructor]
    pub async fn login(
        store_dir: String,
        store_key: Option<Vec<u8>>,
        homeserver: String,
        username: String,
        password: String,
        device_name: String,
    ) -> Result<Arc<Self>, ClientError> {
        in_runtime(async move {
            let store = StoreConfig {
                base: store_dir,
                key: store_key,
            };
            let app = App::login(&store, &homeserver, &username, &password, &device_name).await?;
            Ok(Arc::new(Self { app }))
        })
        .await
    }

    /// Resumes from the string that `session` returned in an earlier run, with the store key
    /// the device signed in with (none if it had none). `store_dir` is the directory that
    /// was given at sign-in, as it is now, for a platform that moves the app's files (iOS
    /// does, at every update): the device's store is looked for below it. Without it, the
    /// store is taken to be where it was made.
    #[uniffi::constructor(default(store_dir = None))]
    pub async fn restore(
        session: String,
        store_key: Option<Vec<u8>>,
        store_dir: Option<String>,
    ) -> Result<Arc<Self>, ClientError> {
        in_runtime(async move {
            let session = Session::from_json(&session)?;
            let session = match store_dir {
                Some(base) => session.below(&base),
                None => session,
            };
            let app = App::restore(session, store_key.as_deref()).await?;
            Ok(Arc::new(Self { app }))
        })
        .await
    }

    /// Signs in again with a password as the device of `session` (the string `session`
    /// returned), whose sign-in the server ended but kept (`SyncState.SignInAgain`): see
    /// `App::login_again`. `store_key` and `store_dir` as for `restore`. The device keeps
    /// its keys and its store.
    #[uniffi::constructor(default(store_dir = None))]
    pub async fn login_again(
        session: String,
        store_key: Option<Vec<u8>>,
        store_dir: Option<String>,
        password: String,
    ) -> Result<Arc<Self>, ClientError> {
        in_runtime(async move {
            let session = kept_session(&session, store_dir)?;
            let app = App::login_again(session, store_key.as_deref(), &password).await?;
            Ok(Arc::new(Self { app }))
        })
        .await
    }

    /// As `restore`, for a session that another process of the app uses too, on the same
    /// stores (iOS: its extension for notifications): its tokens are renewed by one process
    /// at a time, kept by `keeper` from inside each renewal, and taken from there when the
    /// other process renewed. `subscribe_session` then hears of nothing: the keeper keeps
    /// every renewal. See `renewals.rs` in the core.
    #[uniffi::constructor]
    pub async fn restore_shared(
        session: String,
        store_key: Option<Vec<u8>>,
        store_dir: String,
        keeper: Arc<dyn SessionKeeper>,
    ) -> Result<Arc<Self>, ClientError> {
        in_runtime(async move {
            let session = Session::from_json(&session)?.below(&store_dir);
            let app = App::restore_shared(session, store_key.as_deref(), keeper).await?;
            Ok(Arc::new(Self { app }))
        })
        .await
    }

    /// Everything needed to `restore` later, as an opaque string. It contains the access
    /// token: keep it where the platform keeps secrets.
    pub fn session(&self) -> String {
        self.app.session().to_json()
    }

    /// The directory holding this device's keys and cache, for deleting it after `logout`.
    pub fn store_dir(&self) -> String {
        self.app.session().store.clone()
    }

    pub fn user_id(&self) -> String {
        self.app.user_id().to_owned()
    }

    pub fn diagnostic_log(&self) -> String {
        self.app.diagnostic_log()
    }

    pub fn device_id(&self) -> String {
        self.app.device_id().to_owned()
    }

    pub async fn start_sync(self: Arc<Self>) {
        in_runtime(async move {
            self.app.start_sync().await;
        })
        .await;
    }

    pub async fn stop_sync(self: Arc<Self>) {
        in_runtime(async move {
            self.app.stop_sync().await;
        })
        .await;
    }

    /// Lets go of the device's databases, for an app that its system is about to suspend
    /// (iOS, once the app has left the screen: inside a background task, so that this is
    /// done before the app is). Syncing stops, what is being sent gets some seconds to go
    /// out, and the databases are closed, with no lock of the app's left on them. What was
    /// open, conversations and the list of rooms, stays as it is and goes on after
    /// `resume`; until then what is sent through a conversation waits, and most other
    /// calls that need what the device keeps fail. May be called at any moment, and twice.
    pub async fn pause(self: Arc<Self>) -> Result<(), ClientError> {
        in_runtime(async move { Ok(self.app.pause().await?) }).await
    }

    /// Takes the databases up again after `pause`, sends what was waiting, and syncs
    /// again if the app did: what arrived meanwhile comes in. Calls off a pause that is
    /// still under way. Does nothing when the app is not paused.
    pub async fn resume(self: Arc<Self>) -> Result<(), ClientError> {
        in_runtime(async move { Ok(self.app.resume().await?) }).await
    }

    /// Puts the device away for good, before another client is made on its store in this
    /// process (`login_again`, `begin_oauth_again`, `begin_sso_again` after the server ended
    /// its sign-in): syncing stops, what is under way gets its time as for `pause`, and the
    /// databases are closed, so that nothing of this client writes to them after (see
    /// `App::put_away`). Returns when that is done: half a second as a rule, each wait with
    /// a limit of its own in the core. The client is of no use after it: `resume` does
    /// nothing, and most calls fail. Calling it twice does no harm.
    pub async fn put_away(self: Arc<Self>) -> Result<(), ClientError> {
        in_runtime(async move { Ok(self.app.put_away().await?) }).await
    }

    /// Tells of every renewal of the session's tokens: see `SessionListener`.
    pub fn subscribe_session(&self, listener: Arc<dyn SessionListener>) -> Arc<Subscription> {
        let _runtime = RUNTIME.enter();
        Subscription::new(
            self.app
                .subscribe_session(Box::new(move |session| listener.on_change(session))),
        )
    }

    /// Tells of those whose profile changed, as sync brings it, where the server sends
    /// profiles along: for the screens that show a status to ask again.
    pub fn subscribe_profile_changes(
        &self,
        listener: Arc<dyn ProfileChangesListener>,
    ) -> Arc<Subscription> {
        let _runtime = RUNTIME.enter();
        Subscription::new(
            self.app
                .subscribe_profile_changes(Box::new(move |users| listener.on_change(users))),
        )
    }

    /// Upgrades a room to the version the server makes rooms of now; returns the new room's
    /// ID. The members of a room not anyone may join are invited to the new one.
    pub async fn upgrade_room(self: Arc<Self>, room_id: String) -> Result<String, ClientError> {
        in_runtime(async move { Ok(self.app.upgrade_room(&room_id).await?) }).await
    }

    /// Goes where a room was moved to by an upgrade, joining it if need be; returns its ID.
    pub async fn follow_upgrade(self: Arc<Self>, room_id: String) -> Result<String, ClientError> {
        in_runtime(async move { Ok(self.app.follow_upgrade(&room_id).await?) }).await
    }

    /// As the device signed in, showing a code for a new device to scan: lets it in.
    pub async fn grant_showing(
        self: Arc<Self>,
        login: Arc<QrLogin>,
        listener: Arc<dyn QrStepListener>,
    ) -> Result<(), ClientError> {
        in_runtime(async move {
            let told: smaltino_core::Callback<QrStep> =
                Box::new(move |step| listener.on_step(step));
            Ok(self.app.grant_showing(&login.0, told).await?)
        })
        .await
    }

    /// As the device signed in, having scanned the code a new device shows: lets it in.
    pub async fn grant_scanned(
        self: Arc<Self>,
        login: Arc<QrLogin>,
        code: Vec<u8>,
        listener: Arc<dyn QrStepListener>,
    ) -> Result<(), ClientError> {
        in_runtime(async move {
            let told: smaltino_core::Callback<QrStep> =
                Box::new(move |step| listener.on_step(step));
            Ok(self.app.grant_scanned(&login.0, &code, told).await?)
        })
        .await
    }

    /// Asks to join the room at `address`, with why if `reason` says; returns its ID.
    pub async fn knock(
        self: Arc<Self>,
        address: String,
        reason: Option<String>,
    ) -> Result<String, ClientError> {
        in_runtime(async move {
            self.app
                .knock(&address, reason)
                .await
                .map_err(account_error)
        })
        .await
    }

    /// Those asking to join a room, now and whenever that changes.
    // A string from the foreign side arrives owned.
    #[allow(clippy::needless_pass_by_value)]
    pub fn subscribe_join_requests(
        &self,
        room_id: String,
        listener: Arc<dyn JoinRequestsListener>,
    ) -> Result<Arc<Subscription>, ClientError> {
        let _runtime = RUNTIME.enter();
        Ok(Subscription::new(self.app.subscribe_join_requests(
            &room_id,
            Box::new(move |requests| listener.on_update(requests)),
        )?))
    }

    /// How the user wants pictures (hiding them from strangers), kept with the account.
    pub async fn picture_rules(
        self: Arc<Self>,
    ) -> Result<smaltino_core::PictureRules, ClientError> {
        in_runtime(async move { Ok(self.app.picture_rules().await?) }).await
    }

    /// When pictures and videos in conversations show by themselves, for every device.
    pub async fn set_media_shown(
        self: Arc<Self>,
        media: smaltino_core::ShowMedia,
    ) -> Result<smaltino_core::PictureRules, ClientError> {
        in_runtime(async move { Ok(self.app.set_media_shown(media).await?) }).await
    }

    /// Whether invitations show the pictures of the room and of who invited.
    pub async fn set_invite_pictures(
        self: Arc<Self>,
        shown: bool,
    ) -> Result<smaltino_core::PictureRules, ClientError> {
        in_runtime(async move { Ok(self.app.set_invite_pictures(shown).await?) }).await
    }

    /// Tells `listener` how the user wants pictures, now and on every change.
    pub async fn subscribe_picture_rules(
        self: Arc<Self>,
        listener: Arc<dyn PictureRulesListener>,
    ) -> Result<Arc<Subscription>, ClientError> {
        in_runtime(async move {
            Ok(Subscription::new(
                self.app
                    .subscribe_picture_rules(Box::new(move |rules| listener.on_update(rules)))
                    .await?,
            ))
        })
        .await
    }

    /// The theme chosen for the account, as this device knows it.
    pub async fn theme_choice(self: Arc<Self>) -> smaltino_core::ThemeChoice {
        in_runtime(async move { self.app.theme_choice().await }).await
    }

    /// Chooses the theme for every device of the account.
    pub async fn set_theme_choice(
        self: Arc<Self>,
        choice: smaltino_core::ThemeChoice,
    ) -> Result<(), ClientError> {
        in_runtime(async move { Ok(self.app.set_theme_choice(choice).await?) }).await
    }

    /// Tells `listener` the theme chosen for the account, now and on every change.
    pub async fn subscribe_theme_choice(
        self: Arc<Self>,
        listener: Arc<dyn ThemeChoiceListener>,
    ) -> Result<Arc<Subscription>, ClientError> {
        in_runtime(async move {
            Ok(Subscription::new(
                self.app
                    .subscribe_theme_choice(Box::new(move |choice| listener.on_change(choice)))
                    .await?,
            ))
        })
        .await
    }

    /// Tells `listener` the user's own lists of conversations, now and on every change, also of
    /// what is unread in them.
    pub async fn subscribe_own_lists(
        self: Arc<Self>,
        listener: Arc<dyn OwnListsListener>,
    ) -> Arc<Subscription> {
        in_runtime(async move {
            Subscription::new(
                self.app
                    .subscribe_own_lists(Box::new(move |lists| listener.on_change(lists)))
                    .await,
            )
        })
        .await
    }

    /// Makes a list of the user's own with nothing in it yet; its name comes back as it is
    /// kept.
    pub async fn make_own_list(self: Arc<Self>, name: String) -> Result<String, ClientError> {
        in_runtime(async move { Ok(self.app.make_own_list(&name).await?) }).await
    }

    /// Gives a list another name; it comes back as it is kept.
    pub async fn rename_own_list(
        self: Arc<Self>,
        name: String,
        to: String,
    ) -> Result<String, ClientError> {
        in_runtime(async move { Ok(self.app.rename_own_list(&name, &to).await?) }).await
    }

    /// Deletes a list; its conversations stay as they are.
    pub async fn delete_own_list(self: Arc<Self>, name: String) -> Result<(), ClientError> {
        in_runtime(async move { Ok(self.app.delete_own_list(&name).await?) }).await
    }

    /// Puts the lists in this order.
    pub async fn order_own_lists(self: Arc<Self>, names: Vec<String>) -> Result<(), ClientError> {
        in_runtime(async move { Ok(self.app.order_own_lists(names).await?) }).await
    }

    /// Has a list hold `chosen` of the conversations that were `shown` to choose from; the
    /// others are left as they are.
    pub async fn choose_in_own_list(
        self: Arc<Self>,
        name: String,
        shown: Vec<String>,
        chosen: Vec<String>,
    ) -> Result<(), ClientError> {
        in_runtime(async move { Ok(self.app.choose_in_own_list(&name, shown, chosen).await?) })
            .await
    }

    /// The ID of a room's first event at or after `timestamp` (milliseconds; 0 for its very
    /// start), or none where nothing was said since: for going to a date.
    pub async fn event_at(
        self: Arc<Self>,
        room_id: String,
        timestamp: u64,
    ) -> Result<Option<String>, ClientError> {
        in_runtime(async move { Ok(self.app.event_at(&room_id, timestamp).await?) }).await
    }

    /// Sends words, a file, or a file with words under it to each of several rooms, side by
    /// side: `listener` is told how it went in each, as each one's outcome comes; all of them
    /// at the end, in the order of `room_ids` (`App::send_to_rooms`).
    pub async fn send_to_rooms(
        self: Arc<Self>,
        room_ids: Vec<String>,
        what: smaltino_core::Outgoing,
        listener: Arc<dyn SentToListener>,
    ) -> Result<Vec<smaltino_core::SentTo>, ClientError> {
        in_runtime(async move {
            let told: smaltino_core::Callback<smaltino_core::SentTo> =
                Box::new(move |sent| listener.on_sent(sent));
            Ok(self.app.send_to_rooms(&room_ids, &what, told).await)
        })
        .await
    }

    /// "Try again" for a room where sending to several went wrong: what waits there of it
    /// (`SentTo.waiting`) is sent once more, in its place (`App::send_again`).
    pub async fn send_again(
        self: Arc<Self>,
        room_id: String,
        waiting: Vec<String>,
    ) -> Result<smaltino_core::SentTo, ClientError> {
        in_runtime(async move { Ok(self.app.send_again(&room_id, &waiting).await) }).await
    }

    /// A room's conversation from its start, oldest first, to export; `listener` is told
    /// how many events have been gathered, as they come.
    pub async fn export_room(
        self: Arc<Self>,
        room_id: String,
        period: smaltino_core::ExportPeriod,
        listener: Arc<dyn ExportListener>,
    ) -> Result<Vec<smaltino_core::ExportedEvent>, ClientError> {
        in_runtime(async move {
            let told: smaltino_core::Callback<smaltino_core::ExportProgress> =
                Box::new(move |progress| listener.on_progress(progress));
            Ok(self.app.export_room(&room_id, period, told).await?)
        })
        .await
    }

    /// A room's conversation over `period` as JSON, to export.
    pub async fn export_room_json(
        self: Arc<Self>,
        room_id: String,
        period: smaltino_core::ExportPeriod,
        listener: Arc<dyn ExportListener>,
    ) -> Result<String, ClientError> {
        in_runtime(async move {
            let told: smaltino_core::Callback<smaltino_core::ExportProgress> =
                Box::new(move |progress| listener.on_progress(progress));
            Ok(self.app.export_room_json(&room_id, period, told).await?)
        })
        .await
    }

    /// Starts sharing the user's place in a room for `minutes` (live location); the places
    /// follow by `share_location_now`.
    pub async fn start_sharing_location(
        self: Arc<Self>,
        room_id: String,
        minutes: u32,
    ) -> Result<(), ClientError> {
        in_runtime(async move { Ok(self.app.start_sharing_location(&room_id, minutes).await?) })
            .await
    }

    /// Tells a room where the user is now, in a share going on there.
    pub async fn share_location_now(
        self: Arc<Self>,
        room_id: String,
        latitude: f64,
        longitude: f64,
        uncertainty: Option<f64>,
    ) -> Result<(), ClientError> {
        in_runtime(async move {
            Ok(self
                .app
                .share_location_now(&room_id, latitude, longitude, uncertainty)
                .await?)
        })
        .await
    }

    /// Stops sharing the user's place in a room.
    pub async fn stop_sharing_location(
        self: Arc<Self>,
        room_id: String,
    ) -> Result<(), ClientError> {
        in_runtime(async move { Ok(self.app.stop_sharing_location(&room_id).await?) }).await
    }

    /// The rooms the user shares their place in now, and until when.
    pub async fn sharing_location(
        self: Arc<Self>,
    ) -> Result<Vec<smaltino_core::LocationShare>, ClientError> {
        in_runtime(async move { Ok(self.app.sharing_location().await?) }).await
    }

    /// Lets someone who asked into a room, or refuses them, with why if `reason` says.
    pub async fn answer_join_request(
        self: Arc<Self>,
        room_id: String,
        user_id: String,
        let_in: bool,
        reason: Option<String>,
    ) -> Result<(), ClientError> {
        in_runtime(async move {
            Ok(self
                .app
                .answer_join_request(&room_id, &user_id, let_in, reason)
                .await?)
        })
        .await
    }

    /// Someone's status (the user's own too), or null.
    pub async fn status_of(
        self: Arc<Self>,
        user_id: String,
    ) -> Result<Option<Status>, ClientError> {
        in_runtime(async move { Ok(self.app.status_of(&user_id).await?) }).await
    }

    /// Sets the user's own status, or with null takes it away.
    pub async fn set_status(self: Arc<Self>, status: Option<Status>) -> Result<(), ClientError> {
        in_runtime(async move { Ok(self.app.set_status(status).await?) }).await
    }

    pub fn subscribe_sync_state(&self, listener: Arc<dyn SyncStateListener>) -> Arc<Subscription> {
        let _runtime = RUNTIME.enter();
        Subscription::new(
            self.app
                .subscribe_sync_state(Box::new(move |state| listener.on_change(state))),
        )
    }

    /// Whether the server's admin locked or suspended the account: see
    /// `App::subscribe_account_state`.
    pub fn subscribe_account_state(
        &self,
        listener: Arc<dyn AccountStateListener>,
    ) -> Arc<Subscription> {
        let _runtime = RUNTIME.enter();
        Subscription::new(
            self.app
                .subscribe_account_state(Box::new(move |state| listener.on_change(state))),
        )
    }

    /// Whether the app is catching up with the server: see `App::subscribe_catching_up`.
    pub fn subscribe_catching_up(
        &self,
        listener: Arc<dyn CatchingUpListener>,
    ) -> Arc<Subscription> {
        let _runtime = RUNTIME.enter();
        Subscription::new(self.app.subscribe_catching_up(Box::new(move |catching_up| {
            listener.on_change(catching_up);
        })))
    }

    /// Returns once the app has caught up with the server, and whether it has: see
    /// `App::caught_up`.
    pub async fn caught_up(self: Arc<Self>) -> bool {
        in_runtime(async move { self.app.caught_up().await }).await
    }

    pub fn subscribe_rooms(
        &self,
        listener: Arc<dyn RoomListListener>,
    ) -> Arc<RoomListSubscription> {
        let _runtime = RUNTIME.enter();
        let handle = self
            .app
            .subscribe_rooms(Box::new(move |list| listener.on_update(list)));
        Arc::new(RoomListSubscription(Mutex::new(Some(handle))))
    }

    #[allow(clippy::needless_pass_by_value)]
    pub fn subscribe_filtered_rooms(
        &self,
        filters: Vec<RoomListFilter>,
        room_ids: Option<Vec<String>>,
        query: String,
        listener: Arc<dyn RoomListListener>,
    ) -> Arc<RoomListSubscription> {
        let _runtime = RUNTIME.enter();
        let handle = self.app.subscribe_filtered_rooms(
            filters,
            room_ids,
            &query,
            Box::new(move |list| listener.on_update(list)),
        );
        Arc::new(RoomListSubscription(Mutex::new(Some(handle))))
    }

    /// Opens a room. The timeline stays live for as long as the returned object is kept.
    pub async fn open_timeline(
        self: Arc<Self>,
        room_id: String,
        listener: Arc<dyn TimelineListener>,
    ) -> Result<Arc<Timeline>, ClientError> {
        in_runtime(async move {
            let on_update = Box::new(move |items| listener.on_update(items));
            let handle = self.app.open_timeline(&room_id, on_update).await?;
            Ok(Arc::new(Timeline { handle }))
        })
        .await
    }

    /// Opens a room for the conversation on screen: as `open_timeline`, telling what
    /// changed rather than the whole list (`TimelineChangeListener`).
    pub async fn open_timeline_changes(
        self: Arc<Self>,
        room_id: String,
        listener: Arc<dyn TimelineChangeListener>,
    ) -> Result<Arc<Timeline>, ClientError> {
        in_runtime(async move {
            let on_changes = Box::new(move |changes| listener.on_changes(changes));
            let handle = self.app.open_timeline_changes(&room_id, on_changes).await?;
            Ok(Arc::new(Timeline { handle }))
        })
        .await
    }

    /// Joins the call of a room, or starts it: see `App::join_call`. The call lasts for as
    /// long as the returned object is kept, or until it is left.
    pub async fn join_call(
        self: Arc<Self>,
        room_id: String,
        listener: Arc<dyn CallListener>,
    ) -> Result<Arc<Call>, ClientError> {
        in_runtime(async move {
            let on_update = Box::new(move |update| listener.on_update(update));
            let handle = self.app.join_call(&room_id, on_update).await?;
            Ok(Arc::new(Call {
                handle: Mutex::new(Some(Arc::new(handle))),
            }))
        })
        .await
    }

    /// The encrypted conversation with just this person, made if `make`: see
    /// `App::direct_call_room`.
    pub async fn direct_call_room(
        self: Arc<Self>,
        user_id: String,
        make: bool,
    ) -> Result<Option<String>, ClientError> {
        in_runtime(async move { Ok(self.app.direct_call_room(&user_id, make).await?) }).await
    }

    /// Calls one person: see `App::join_person_call`.
    pub async fn join_person_call(
        self: Arc<Self>,
        room_id: String,
        user_id: String,
        video: bool,
        listener: Arc<dyn CallListener>,
    ) -> Result<Arc<Call>, ClientError> {
        in_runtime(async move {
            let on_update = Box::new(move |update| listener.on_update(update));
            let handle = self
                .app
                .join_person_call(&room_id, &user_id, video, on_update)
                .await?;
            Ok(Arc::new(Call {
                handle: Mutex::new(Some(Arc::new(handle))),
            }))
        })
        .await
    }

    /// Opens a room at one of its events: see `App::open_timeline_at`.
    pub async fn open_timeline_at(
        self: Arc<Self>,
        room_id: String,
        event_id: String,
        listener: Arc<dyn TimelineListener>,
    ) -> Result<Arc<Timeline>, ClientError> {
        in_runtime(async move {
            let on_update = Box::new(move |items| listener.on_update(items));
            let handle = self
                .app
                .open_timeline_at(&room_id, &event_id, on_update)
                .await?;
            Ok(Arc::new(Timeline { handle }))
        })
        .await
    }

    /// As `open_timeline_at`, telling what changed (`TimelineChangeListener`).
    pub async fn open_timeline_at_changes(
        self: Arc<Self>,
        room_id: String,
        event_id: String,
        listener: Arc<dyn TimelineChangeListener>,
    ) -> Result<Arc<Timeline>, ClientError> {
        in_runtime(async move {
            let on_changes = Box::new(move |changes| listener.on_changes(changes));
            let handle = self
                .app
                .open_timeline_at_changes(&room_id, &event_id, on_changes)
                .await?;
            Ok(Arc::new(Timeline { handle }))
        })
        .await
    }

    /// The thread an event was said in, by the message it hangs under; none for the room.
    pub async fn thread_of(
        self: Arc<Self>,
        room_id: String,
        event_id: String,
    ) -> Result<Option<String>, ClientError> {
        in_runtime(async move { Ok(self.app.thread_of(&room_id, &event_id).await?) }).await
    }

    /// Opens the thread under a message of a room: see `App::open_thread`.
    pub async fn open_thread(
        self: Arc<Self>,
        room_id: String,
        root_event_id: String,
        listener: Arc<dyn TimelineListener>,
    ) -> Result<Arc<Timeline>, ClientError> {
        in_runtime(async move {
            let on_update = Box::new(move |items| listener.on_update(items));
            let handle = self
                .app
                .open_thread(&room_id, &root_event_id, on_update)
                .await?;
            Ok(Arc::new(Timeline { handle }))
        })
        .await
    }

    /// As `open_thread`, telling what changed (`TimelineChangeListener`).
    pub async fn open_thread_changes(
        self: Arc<Self>,
        room_id: String,
        root_event_id: String,
        listener: Arc<dyn TimelineChangeListener>,
    ) -> Result<Arc<Timeline>, ClientError> {
        in_runtime(async move {
            let on_changes = Box::new(move |changes| listener.on_changes(changes));
            let handle = self
                .app
                .open_thread_changes(&room_id, &root_event_id, on_changes)
                .await?;
            Ok(Arc::new(Timeline { handle }))
        })
        .await
    }

    /// Joins a room by ID; this is also how an invitation is accepted.
    pub async fn join_room(self: Arc<Self>, room_id: String) -> Result<(), ClientError> {
        in_runtime(async move { Ok(self.app.join_room(&room_id).await?) }).await
    }

    /// Leaves a room, or declines an invitation to it.
    pub async fn leave_room(self: Arc<Self>, room_id: String) -> Result<(), ClientError> {
        in_runtime(async move { Ok(self.app.leave_room(&room_id).await?) }).await
    }

    /// Folds the invitations in the list away, or opens them again: [`RoomList`] says so, and
    /// has them open again once a new one comes.
    pub async fn fold_invitations(self: Arc<Self>, folded: bool) -> Result<(), ClientError> {
        in_runtime(async move { Ok(self.app.fold_invitations(folded).await?) }).await
    }

    pub async fn invite(
        self: Arc<Self>,
        room_id: String,
        user_id: String,
    ) -> Result<(), ClientError> {
        in_runtime(async move { Ok(self.app.invite(&room_id, &user_id).await?) }).await
    }

    /// A `matrix.to` link to a room, to give to others.
    pub async fn room_link(self: Arc<Self>, room_id: String) -> Result<String, ClientError> {
        in_runtime(async move { Ok(self.app.room_link(&room_id).await?) }).await
    }

    /// The files sent into a room, latest first: some of them, and `more` to hand back
    /// for older ones.
    pub async fn room_files(
        self: Arc<Self>,
        room_id: String,
        more: Option<String>,
    ) -> Result<RoomFiles, ClientError> {
        in_runtime(async move { Ok(self.app.room_files(&room_id, more.as_deref()).await?) }).await
    }

    /// The polls asked in a room, latest first: some of them, and `more` to hand back for
    /// older ones.
    pub async fn room_polls(
        self: Arc<Self>,
        room_id: String,
        more: Option<String>,
    ) -> Result<RoomPolls, ClientError> {
        in_runtime(async move { Ok(self.app.room_polls(&room_id, more.as_deref()).await?) }).await
    }

    /// Creates a room, invites the given people, and returns its ID. Inside the space
    /// given, if one is: its members may join it. A `public_room` anyone may join, and the
    /// server lists; by the `address` given, if one is, the part before the colon (an address
    /// that cannot be had throws `AddressTaken` or `AddressInvalid`). See
    /// `App::create_room_with`.
    #[uniffi::method(default(public_room = false, address = None))]
    pub async fn create_room(
        self: Arc<Self>,
        name: Option<String>,
        invite: Vec<String>,
        encrypted: bool,
        space: Option<String>,
        public_room: bool,
        address: Option<String>,
    ) -> Result<String, ClientError> {
        in_runtime(async move {
            Ok(self
                .app
                .create_room_with(
                    name.as_deref(),
                    &invite,
                    encrypted,
                    space.as_deref(),
                    public_room,
                    address.as_deref(),
                )
                .await?)
        })
        .await
    }

    /// Creates a space that only those invited may join, and returns its ID.
    pub async fn create_space(
        self: Arc<Self>,
        name: String,
        invite: Vec<String>,
    ) -> Result<String, ClientError> {
        in_runtime(async move { Ok(self.app.create_space(&name, &invite).await?) }).await
    }

    /// The spaces the user is in and may put rooms in, by their IDs.
    pub async fn spaces_to_add_to(self: Arc<Self>) -> Vec<String> {
        in_runtime(async move { self.app.spaces_to_add_to().await }).await
    }

    /// The ID of the direct chat with this person; created, and the person invited, if
    /// there is none yet.
    pub async fn start_direct_chat(
        self: Arc<Self>,
        user_id: String,
    ) -> Result<String, ClientError> {
        in_runtime(async move { Ok(self.app.start_direct_chat(&user_id).await?) }).await
    }

    /// Looks someone up by full Matrix ID; `None` if there is no such user.
    pub async fn find_person(
        self: Arc<Self>,
        user_id: String,
    ) -> Result<Option<Person>, ClientError> {
        in_runtime(async move { Ok(self.app.find_person(&user_id).await?) }).await
    }

    /// Parental control as it stands on this device.
    pub fn parental(&self) -> Parental {
        self.app.parental()
    }

    /// Sets parental control's code, five digits.
    pub async fn set_parental_code(self: Arc<Self>, code: String) -> Result<Parental, ClientError> {
        in_runtime(async move { Ok(self.app.set_parental_code(&code).await?) }).await
    }

    /// Opens parental control with its code, until it is locked again.
    // A string from the foreign side arrives owned.
    #[allow(clippy::needless_pass_by_value)]
    pub fn unlock_parental(&self, code: String) -> Result<Parental, ClientError> {
        let _runtime = RUNTIME.enter();
        Ok(self.app.unlock_parental(&code)?)
    }

    /// Locks parental control again.
    pub fn lock_parental(&self) -> Parental {
        let _runtime = RUNTIME.enter();
        self.app.lock_parental()
    }

    /// Switches parental control on or off, with the rooms and people it allows.
    pub async fn set_parental(
        self: Arc<Self>,
        enabled: bool,
        rooms: Vec<String>,
        people: Vec<String>,
    ) -> Result<Parental, ClientError> {
        in_runtime(async move { Ok(self.app.set_parental(enabled, rooms, people).await?) }).await
    }

    /// The people of the rooms the user is in, for parental control to allow.
    pub async fn people_of_rooms(self: Arc<Self>) -> Result<Vec<Person>, ClientError> {
        in_runtime(async move { Ok(self.app.people_of_rooms().await?) }).await
    }

    /// Searches the homeserver's user directory.
    pub async fn search_people(
        self: Arc<Self>,
        query: String,
        limit: u32,
    ) -> Result<Vec<Person>, ClientError> {
        in_runtime(async move { Ok(self.app.search_people(&query, limit).await?) }).await
    }

    /// Finds the messages of a room that say `text` and pass `filter`. An unencrypted room
    /// is searched by the homeserver, any other by this device among the messages it
    /// holds. `more` is what an earlier answer gave for the rest of its results.
    pub async fn search_room(
        self: Arc<Self>,
        room_id: String,
        text: String,
        filter: SearchFilter,
        more: Option<String>,
    ) -> Result<SearchResults, ClientError> {
        in_runtime(async move {
            Ok(self
                .app
                .search_room(&room_id, &text, &filter, more.as_deref())
                .await?)
        })
        .await
    }

    /// What a search can ask beside its words in the room `room_id`, or with none in all
    /// rooms: only what the server applies itself, where the server searches.
    pub async fn search_abilities(
        self: Arc<Self>,
        room_id: Option<String>,
    ) -> Result<SearchAbilities, ClientError> {
        in_runtime(async move { Ok(self.app.search_abilities(room_id.as_deref()).await?) }).await
    }

    /// Loads older messages from the homeserver, so that a search on this device reaches
    /// further back: of the room `room_id`, or with none of every encrypted room.
    pub async fn search_further_back(
        self: Arc<Self>,
        room_id: Option<String>,
    ) -> Result<(), ClientError> {
        in_runtime(async move { Ok(self.app.search_further_back(room_id.as_deref()).await?) }).await
    }

    /// The preview of the first link in `text`, a message of the room `room_id`, if there
    /// is one to show. The homeserver fetches the page; about a link from an encrypted
    /// room it is asked only with `sealed_too`. The preview's `image` is for `avatar`.
    /// `html` is the message's formatting, where it has any (the `html` of its body): the
    /// preview is then of the first link that shows.
    pub async fn link_preview(
        self: Arc<Self>,
        room_id: String,
        text: String,
        html: Option<String>,
        sealed_too: bool,
    ) -> Result<Option<LinkPreview>, ClientError> {
        in_runtime(async move {
            Ok(self
                .app
                .link_preview(&room_id, &text, html.as_deref(), sealed_too)
                .await?)
        })
        .await
    }

    /// Whether the homeserver makes previews of links, as it says (`m.preview_url`, Matrix
    /// 1.20); true where it says nothing of them. Where it makes none, the box neither
    /// fetches nor offers one.
    pub async fn previews_available(self: Arc<Self>) -> bool {
        in_runtime(async move { self.app.previews_available().await }).await
    }

    /// As `link_preview`, but the homeserver is asked anew, whatever it answered before:
    /// for the user who tries again where it gave none.
    pub async fn link_preview_again(
        self: Arc<Self>,
        room_id: String,
        text: String,
        html: Option<String>,
        sealed_too: bool,
    ) -> Result<Option<LinkPreview>, ClientError> {
        in_runtime(async move {
            Ok(self
                .app
                .link_preview_again(&room_id, &text, html.as_deref(), sealed_too)
                .await?)
        })
        .await
    }

    /// Finds the messages that say `text` and pass `filter` in all the rooms of the
    /// account. The homeserver is asked about the rooms it can read and no others; this
    /// device searches the rest. `more` is what an earlier answer gave for the rest of the
    /// server's results.
    pub async fn search_all(
        self: Arc<Self>,
        text: String,
        filter: SearchFilter,
        more: Option<String>,
    ) -> Result<SearchResults, ClientError> {
        in_runtime(async move { Ok(self.app.search_all(&text, &filter, more.as_deref()).await?) })
            .await
    }

    /// The bytes of an attachment; `source` comes from a media item of a timeline. With
    /// `fresh`, as the web's `media` has it, they are fetched anew and replace the kept copy
    /// once they have come: for a picture that could not be shown and is tried again.
    #[uniffi::method(default(fresh = false))]
    pub async fn media(
        self: Arc<Self>,
        source: String,
        fresh: bool,
    ) -> Result<Vec<u8>, ClientError> {
        in_runtime(async move { Ok(self.app.media_with_refresh(&source, fresh).await?) }).await
    }

    /// The bytes of a small square version of an `mxc://` picture, such as an avatar.
    pub async fn avatar(
        self: Arc<Self>,
        mxc_uri: String,
        size: u32,
    ) -> Result<Vec<u8>, ClientError> {
        in_runtime(async move { Ok(self.app.avatar(&mxc_uri, size).await?) }).await
    }

    /// The user's own name and picture.
    pub async fn profile(self: Arc<Self>) -> Result<Person, ClientError> {
        in_runtime(async move { Ok(self.app.profile().await?) }).await
    }

    pub async fn set_display_name(self: Arc<Self>, name: String) -> Result<(), ClientError> {
        in_runtime(async move { Ok(self.app.set_display_name(&name).await?) }).await
    }

    /// Uploads a picture as the user's avatar and returns its `mxc://` URI.
    pub async fn set_avatar(
        self: Arc<Self>,
        mime: String,
        bytes: Vec<u8>,
    ) -> Result<String, ClientError> {
        in_runtime(async move { Ok(self.app.set_avatar(&mime, bytes).await?) }).await
    }

    /// Announces messages and invitations that arrive from now on.
    pub fn subscribe_announcements(
        &self,
        listener: Arc<dyn AnnouncementListener>,
    ) -> Arc<Subscription> {
        let _runtime = RUNTIME.enter();
        Subscription::new(
            self.app
                .subscribe_announcements(Box::new(move |announcement| {
                    listener.on_announcement(announcement);
                })),
        )
    }

    /// The calls the user is being rung for or told of: those that are on now, and
    /// again whenever that changes.
    pub fn subscribe_rings(&self, listener: Arc<dyn RingListener>) -> Arc<Subscription> {
        let _runtime = RUNTIME.enter();
        Subscription::new(self.app.subscribe_rings(Box::new(move |rings| {
            listener.on_rings(rings);
        })))
    }

    /// Each call the user was rung for and did not answer: the one who called gave up, or
    /// the ring was over.
    pub fn subscribe_missed_calls(
        &self,
        listener: Arc<dyn MissedCallListener>,
    ) -> Arc<Subscription> {
        let _runtime = RUNTIME.enter();
        Subscription::new(self.app.subscribe_missed_calls(Box::new(move |ring| {
            listener.on_missed(ring);
        })))
    }

    /// The rings still on once they have looked with what the sync brought first after a
    /// resume: those that were on as the app left the screen are not sounded or shown again
    /// before (see `App::rings_looked_at`).
    pub async fn rings_looked_at(self: Arc<Self>) -> Vec<Ring> {
        in_runtime(async move { self.app.rings_looked_at().await }).await
    }

    /// Takes the ring of a room away, as when it is answered, without a word to anyone.
    // A string from the foreign side arrives owned.
    #[allow(clippy::needless_pass_by_value)]
    pub fn dismiss_ring(&self, room_id: String) {
        let _runtime = RUNTIME.enter();
        self.app.dismiss_ring(&room_id);
    }

    /// Takes the ring that the event `event_id` in `room_id` is away, as its notification
    /// knows it, whether this device has heard it itself or not, without a word to anyone: it
    /// does not ring here afterwards (its notification's "Answer", which joins the room's
    /// call: a call joined there within a minute answers it, and rings nobody).
    // A string from the foreign side arrives owned.
    #[allow(clippy::needless_pass_by_value)]
    pub fn dismiss_ring_event(&self, room_id: String, event_id: String) -> Result<(), ClientError> {
        let _runtime = RUNTIME.enter();
        Ok(self.app.dismiss_ring_event(&room_id, &event_id)?)
    }

    /// Declines the ring of a room: it is taken away, and the one who called is told, as are
    /// the user's other devices.
    pub async fn decline_ring(self: Arc<Self>, room_id: String) -> Result<(), ClientError> {
        in_runtime(async move { Ok(self.app.decline_ring(&room_id).await?) }).await
    }

    /// Declines the ring that the event `event_id` in `room_id` is, as its notification
    /// knows it, whether this device has heard it itself or not: it does not ring here
    /// afterwards, and the one who called is told.
    pub async fn decline_ring_event(
        self: Arc<Self>,
        room_id: String,
        event_id: String,
    ) -> Result<(), ClientError> {
        in_runtime(async move { Ok(self.app.decline_ring_event(&room_id, &event_id).await?) }).await
    }

    // A string from the foreign side arrives owned.
    #[allow(clippy::needless_pass_by_value)]
    pub fn subscribe_typing(
        &self,
        room_id: String,
        listener: Arc<dyn TypingListener>,
    ) -> Result<Arc<Subscription>, ClientError> {
        let _runtime = RUNTIME.enter();
        Ok(Subscription::new(self.app.subscribe_typing(
            &room_id,
            Box::new(move |people| listener.on_update(people)),
        )?))
    }

    /// What the user may add to a room's conversation (whether they may write, and react),
    /// now and whenever the room's power levels change.
    // A string from the foreign side arrives owned.
    #[allow(clippy::needless_pass_by_value)]
    pub fn subscribe_posting(
        &self,
        room_id: String,
        listener: Arc<dyn PostingListener>,
    ) -> Result<Arc<Subscription>, ClientError> {
        let _runtime = RUNTIME.enter();
        Ok(Subscription::new(self.app.subscribe_posting(
            &room_id,
            Box::new(move |posting| listener.on_update(posting)),
        )?))
    }

    /// Tells the room that the user is typing, or has stopped.
    pub async fn set_typing(
        self: Arc<Self>,
        room_id: String,
        typing: bool,
    ) -> Result<(), ClientError> {
        in_runtime(async move { Ok(self.app.set_typing(&room_id, typing).await?) }).await
    }

    /// The people in a room whose identity changed, on every change.
    // A string from the foreign side arrives owned.
    #[allow(clippy::needless_pass_by_value)]
    pub fn subscribe_identity_changes(
        &self,
        room_id: String,
        listener: Arc<dyn IdentityChangesListener>,
    ) -> Result<Arc<Subscription>, ClientError> {
        let _runtime = RUNTIME.enter();
        Ok(Subscription::new(self.app.subscribe_identity_changes(
            &room_id,
            Box::new(move |changed| listener.on_update(changed)),
        )?))
    }

    /// Takes note of someone's new identity: the warning about it goes.
    pub async fn accept_identity(self: Arc<Self>, user_id: String) -> Result<(), ClientError> {
        in_runtime(async move { Ok(self.app.accept_identity(&user_id).await?) }).await
    }

    /// Withdraws the verification of someone whose identity changed after it.
    pub async fn withdraw_verification(
        self: Arc<Self>,
        user_id: String,
    ) -> Result<(), ClientError> {
        in_runtime(async move { Ok(self.app.withdraw_verification(&user_id).await?) }).await
    }

    /// A room's name, topic and members, and what the user may change, now and on every
    /// change.
    // A string from the foreign side arrives owned.
    #[allow(clippy::needless_pass_by_value)]
    pub fn subscribe_room_details(
        &self,
        room_id: String,
        listener: Arc<dyn RoomDetailsListener>,
    ) -> Result<Arc<Subscription>, ClientError> {
        let _runtime = RUNTIME.enter();
        Ok(Subscription::new(self.app.subscribe_room_details(
            &room_id,
            Box::new(move |details| listener.on_update(details)),
        )?))
    }

    /// Gives a room a name, or with an empty one takes its name away.
    pub async fn set_room_name(
        self: Arc<Self>,
        room_id: String,
        name: String,
    ) -> Result<(), ClientError> {
        in_runtime(async move { Ok(self.app.set_room_name(&room_id, &name).await?) }).await
    }

    /// Gives a room a picture.
    pub async fn set_room_picture(
        self: Arc<Self>,
        room_id: String,
        mime: String,
        bytes: Vec<u8>,
    ) -> Result<(), ClientError> {
        in_runtime(async move { Ok(self.app.set_room_picture(&room_id, &mime, bytes).await?) })
            .await
    }

    /// Says what a room is about; an empty topic clears it.
    pub async fn set_room_topic(
        self: Arc<Self>,
        room_id: String,
        topic: String,
    ) -> Result<(), ClientError> {
        in_runtime(async move { Ok(self.app.set_room_topic(&room_id, &topic).await?) }).await
    }

    /// Takes someone out of a room, or takes back their invitation to it.
    pub async fn remove_member(
        self: Arc<Self>,
        room_id: String,
        user_id: String,
    ) -> Result<(), ClientError> {
        in_runtime(async move { Ok(self.app.remove_member(&room_id, &user_id).await?) }).await
    }

    /// Bans someone from a room.
    pub async fn ban_member(
        self: Arc<Self>,
        room_id: String,
        user_id: String,
        reason: Option<String>,
    ) -> Result<(), ClientError> {
        in_runtime(async move {
            Ok(self
                .app
                .ban_member(&room_id, &user_id, reason.as_deref())
                .await?)
        })
        .await
    }

    /// Does what was written in a room if it is a command such as `/invite` or `/topic`;
    /// see `App::run_command`. With `done` false it is a message, still to be sent.
    pub async fn run_command(
        self: Arc<Self>,
        room_id: String,
        text: String,
    ) -> Result<Commanded, ClientError> {
        in_runtime(async move { Ok(self.app.run_command(&room_id, &text).await?) }).await
    }

    /// How the user keeps a room: favourite, marked unread, how much they hear of it (`None`
    /// while this device does not know yet: ask again when `subscribe_hearing` tells of the
    /// account's rules).
    pub async fn tending(self: Arc<Self>, room_id: String) -> Result<Tending, ClientError> {
        in_runtime(async move { Ok(self.app.tending(&room_id).await?) }).await
    }

    /// How a room is run, and what of that the user may change, now and on every change.
    // A string from the foreign side arrives owned.
    #[allow(clippy::needless_pass_by_value)]
    pub fn subscribe_room_settings(
        &self,
        room_id: String,
        listener: Arc<dyn RoomSettingsListener>,
    ) -> Result<Arc<Subscription>, ClientError> {
        let _runtime = RUNTIME.enter();
        Ok(Subscription::new(self.app.subscribe_room_settings(
            &room_id,
            Box::new(move |settings| listener.on_update(settings)),
        )?))
    }

    /// How a room is run, and what of that the user may change.
    pub async fn room_settings(
        self: Arc<Self>,
        room_id: String,
    ) -> Result<RoomSettings, ClientError> {
        in_runtime(async move { Ok(self.app.room_settings(&room_id).await?) }).await
    }

    /// For developer mode: a room's version, creator, state and account data, as JSON.
    pub async fn room_sources(
        self: Arc<Self>,
        room_id: String,
    ) -> Result<RoomSources, ClientError> {
        in_runtime(async move { Ok(self.app.room_sources(&room_id).await?) }).await
    }

    /// Says who may come into a room.
    pub async fn set_joining(
        self: Arc<Self>,
        room_id: String,
        joining: Joining,
    ) -> Result<(), ClientError> {
        in_runtime(async move { Ok(self.app.set_joining(&room_id, joining).await?) }).await
    }

    /// Says who may read what was said in a room before.
    pub async fn set_history(
        self: Arc<Self>,
        room_id: String,
        history: History,
    ) -> Result<(), ClientError> {
        in_runtime(async move { Ok(self.app.set_history(&room_id, history).await?) }).await
    }

    /// Gives a room an address, or takes its address away with none.
    pub async fn set_address(
        self: Arc<Self>,
        room_id: String,
        address: Option<String>,
    ) -> Result<(), ClientError> {
        in_runtime(async move { Ok(self.app.set_address(&room_id, address.as_deref()).await?) })
            .await
    }

    /// Has the homeserver list a room for anyone to find, or not.
    pub async fn set_listed(
        self: Arc<Self>,
        room_id: String,
        listed: bool,
    ) -> Result<(), ClientError> {
        in_runtime(async move { Ok(self.app.set_listed(&room_id, listed).await?) }).await
    }

    /// Switches encryption on in a room, for good.
    pub async fn encrypt_room(self: Arc<Self>, room_id: String) -> Result<(), ClientError> {
        in_runtime(async move { Ok(self.app.encrypt_room(&room_id).await?) }).await
    }

    /// Says which role it takes to do each thing in a room: what differs from `before`, the
    /// roles as they were shown.
    pub async fn set_levels(
        self: Arc<Self>,
        room_id: String,
        before: Levels,
        levels: Levels,
    ) -> Result<(), ClientError> {
        in_runtime(async move { Ok(self.app.set_levels(&room_id, before, levels).await?) }).await
    }

    /// Puts what it takes to do each thing in a room back to what it usually takes. Who has
    /// which role stays.
    pub async fn reset_levels(self: Arc<Self>, room_id: String) -> Result<(), ClientError> {
        in_runtime(async move { Ok(self.app.reset_levels(&room_id).await?) }).await
    }

    /// Gives someone in a room a role.
    pub async fn set_role(
        self: Arc<Self>,
        room_id: String,
        user_id: String,
        role: Role,
    ) -> Result<(), ClientError> {
        in_runtime(async move { Ok(self.app.set_role(&room_id, &user_id, role).await?) }).await
    }

    /// What a room keeps pinned, and whether the user may change that.
    pub async fn pins(self: Arc<Self>, room_id: String) -> Result<Pins, ClientError> {
        in_runtime(async move { Ok(self.app.pins(&room_id).await?) }).await
    }

    /// Pins a message of a room, or takes it off the pinned ones.
    pub async fn set_pinned(
        self: Arc<Self>,
        room_id: String,
        event_id: String,
        pinned: bool,
    ) -> Result<(), ClientError> {
        in_runtime(async move { Ok(self.app.set_pinned(&room_id, &event_id, pinned).await?) }).await
    }

    /// Has the homeserver wake this device through a push gateway; `account`, a tag of the
    /// app's own for this account, comes back with every push through it (never the Matrix
    /// ID: the gateway sees it). None where the app has no need of it. `among_several`: the
    /// device is woken for other accounts too, and the app puts the number on its icon
    /// itself (`App::set_pusher`).
    #[uniffi::method(default(account = None, among_several = false))]
    #[allow(clippy::too_many_arguments)]
    pub async fn set_pusher(
        self: Arc<Self>,
        gateway: String,
        app_id: String,
        pushkey: String,
        device_name: String,
        language: String,
        account: Option<String>,
        among_several: bool,
    ) -> Result<(), ClientError> {
        in_runtime(async move {
            Ok(self
                .app
                .set_pusher(
                    &gateway,
                    &app_id,
                    &pushkey,
                    &device_name,
                    &language,
                    account.as_deref(),
                    among_several,
                )
                .await?)
        })
        .await
    }

    /// Whether the homeserver lists this device's pusher, and so would wake it.
    pub async fn has_pusher(
        self: Arc<Self>,
        app_id: String,
        pushkey: String,
    ) -> Result<bool, ClientError> {
        in_runtime(async move { Ok(self.app.has_pusher(&app_id, &pushkey).await?) }).await
    }

    /// Stops the homeserver waking this device through that key.
    pub async fn remove_pusher(
        self: Arc<Self>,
        app_id: String,
        pushkey: String,
    ) -> Result<(), ClientError> {
        in_runtime(async move { Ok(self.app.remove_pusher(&app_id, &pushkey).await?) }).await
    }

    /// Whether the user may delete what others wrote in a room.
    pub async fn may_delete_others(self: Arc<Self>, room_id: String) -> Result<bool, ClientError> {
        in_runtime(async move { Ok(self.app.may_delete_others(&room_id).await?) }).await
    }

    /// Puts a room among the favourites, or takes it out.
    pub async fn set_favourite(
        self: Arc<Self>,
        room_id: String,
        favourite: bool,
    ) -> Result<(), ClientError> {
        in_runtime(async move { Ok(self.app.set_favourite(&room_id, favourite).await?) }).await
    }

    /// The emoji picked, the most often picked first, kept with the account. None where
    /// neither the account nor a pick here supplies a list; an empty list clears what the
    /// device kept of earlier picks.
    pub async fn recent_emoji(self: Arc<Self>) -> Result<Option<Vec<String>>, ClientError> {
        in_runtime(async move { Ok(self.app.recent_emoji_if_set().await?) }).await
    }

    /// Tells the account that an emoji was picked: it counts once more, on every device.
    pub async fn emoji_picked(self: Arc<Self>, emoji: String) -> Result<(), ClientError> {
        in_runtime(async move { Ok(self.app.emoji_picked(&emoji).await?) }).await
    }

    /// The rooms the user has left or was banned from, as this device knows them; not
    /// those forgotten.
    pub async fn left_rooms(self: Arc<Self>) -> Result<Vec<smaltino_core::LeftRoom>, ClientError> {
        in_runtime(async move { Ok(self.app.left_rooms().await?) }).await
    }

    /// Forgets a room the user is no longer in.
    pub async fn forget_room(self: Arc<Self>, room_id: String) -> Result<(), ClientError> {
        in_runtime(async move { Ok(self.app.forget_room(&room_id).await?) }).await
    }

    /// Puts a room aside as of low priority, or takes it back.
    pub async fn set_low_priority(
        self: Arc<Self>,
        room_id: String,
        low: bool,
    ) -> Result<(), ClientError> {
        in_runtime(async move { Ok(self.app.set_low_priority(&room_id, low).await?) }).await
    }

    /// Marks a room as unread, or as read.
    pub async fn mark_room_unread(
        self: Arc<Self>,
        room_id: String,
        unread: bool,
    ) -> Result<(), ClientError> {
        in_runtime(async move { Ok(self.app.mark_room_unread(&room_id, unread).await?) }).await
    }

    /// Marks a room read through the message shown on a notification.
    pub async fn mark_notification_read(
        self: Arc<Self>,
        room_id: String,
        event_id: String,
    ) -> Result<(), ClientError> {
        in_runtime(async move { Ok(self.app.mark_notification_read(&room_id, &event_id).await?) })
            .await
    }

    /// What waits to be read in a room, oldest first, the newest `at_most`: see
    /// `App::unread_messages`.
    pub async fn unread_messages(
        self: Arc<Self>,
        room_id: String,
        at_most: u32,
    ) -> Result<Vec<Announcement>, ClientError> {
        in_runtime(async move { Ok(self.app.unread_messages(&room_id, at_most).await?) }).await
    }

    /// Sends words to a room without its conversation open, and marks it read.
    pub async fn answer(self: Arc<Self>, room_id: String, text: String) -> Result<(), ClientError> {
        in_runtime(async move { Ok(self.app.answer(&room_id, &text).await?) }).await
    }

    /// Chooses how much of a room the user is told about; done once this device has the
    /// choice back from the server, and fails if it has not come back in time.
    pub async fn set_notifying(
        self: Arc<Self>,
        room_id: String,
        how: Notifying,
    ) -> Result<(), ClientError> {
        in_runtime(async move { Ok(self.app.set_notifying(&room_id, how).await?) }).await
    }

    /// Removes the room's own choice and returns the inherited notification mode.
    pub async fn reset_notifying(
        self: Arc<Self>,
        room_id: String,
    ) -> Result<Notifying, ClientError> {
        in_runtime(async move { Ok(self.app.reset_notifying(&room_id).await?) }).await
    }

    /// Hears of a muted room again, as the user's general settings have it (or every
    /// message); returns how much is heard of it now. See `App::unmute_room`.
    pub async fn unmute_room(self: Arc<Self>, room_id: String) -> Result<Notifying, ClientError> {
        in_runtime(async move { Ok(self.app.unmute_room(&room_id).await?) }).await
    }

    /// Slaps someone in a room around a bit with a large trout: see `App::slap`.
    pub async fn slap(
        self: Arc<Self>,
        room_id: String,
        user_id: String,
    ) -> Result<(), ClientError> {
        in_runtime(async move { Ok(self.app.slap(&room_id, &user_id).await?) }).await
    }

    /// Where the account is managed, for one that signs in at its server's own page.
    pub async fn account_page(self: Arc<Self>) -> Option<String> {
        in_runtime(async move { self.app.account_page().await }).await
    }

    /// The account's email addresses, and whether the server lets them be changed here.
    pub async fn email_addresses(
        self: Arc<Self>,
    ) -> Result<smaltino_core::EmailAddresses, ClientError> {
        in_runtime(async move { self.app.email_addresses().await.map_err(account_error) }).await
    }

    /// Has the server mail a code to `address`, to add it to the account; again for the same
    /// address, it mails again.
    pub async fn send_email_code(self: Arc<Self>, address: String) -> Result<(), ClientError> {
        in_runtime(async move {
            self.app
                .send_email_code(&address)
                .await
                .map_err(account_error)
        })
        .await
    }

    /// Puts `address` on the account, after its mail: with the `code` from it, or, without
    /// one, once its link was opened; and the user's `password`.
    pub async fn add_email(
        self: Arc<Self>,
        address: String,
        code: Option<String>,
        password: String,
    ) -> Result<(), ClientError> {
        in_runtime(async move {
            self.app
                .add_email(&address, code, &password)
                .await
                .map_err(account_error)
        })
        .await
    }

    /// Takes `address` off the account.
    pub async fn remove_email(self: Arc<Self>, address: String) -> Result<(), ClientError> {
        in_runtime(async move { self.app.remove_email(&address).await.map_err(account_error) })
            .await
    }

    /// Gives the account a new password, after the one it has now.
    pub async fn change_password(
        self: Arc<Self>,
        old: String,
        new: String,
    ) -> Result<(), ClientError> {
        in_runtime(async move {
            self.app
                .change_password(&old, &new)
                .await
                .map_err(account_error)
        })
        .await
    }

    /// Deletes the account for good, after its password; `erase` asks the server to forget
    /// what it sent too.
    pub async fn delete_account(
        self: Arc<Self>,
        password: String,
        erase: bool,
    ) -> Result<(), ClientError> {
        in_runtime(async move {
            self.app
                .delete_account(&password, erase)
                .await
                .map_err(account_error)
        })
        .await
    }

    /// Reports someone to those who run the homeserver, with why. False where the server does
    /// not take reports of people (before Matrix 1.14): the app says so.
    pub async fn report_person(
        self: Arc<Self>,
        user_id: String,
        reason: String,
    ) -> Result<bool, ClientError> {
        in_runtime(async move { Ok(self.app.report_person(&user_id, &reason).await?) }).await
    }

    /// Whether the user has agreed to the community rules on this account (`App::rules_agreed`).
    pub async fn rules_agreed(self: Arc<Self>) -> bool {
        in_runtime(async move { self.app.rules_agreed().await }).await
    }

    /// Agrees to the community rules, on this device and with the account.
    pub async fn agree_to_rules(self: Arc<Self>) -> Result<(), ClientError> {
        in_runtime(async move { Ok(self.app.agree_to_rules().await?) }).await
    }

    /// Reports a whole room to those who run the homeserver, with why.
    pub async fn report_room(
        self: Arc<Self>,
        room_id: String,
        reason: String,
    ) -> Result<(), ClientError> {
        in_runtime(async move { Ok(self.app.report_room(&room_id, &reason).await?) }).await
    }

    /// Reports an invited room. False means the report succeeded but the decline was not confirmed.
    pub async fn report_and_decline(
        self: Arc<Self>,
        room_id: String,
        reason: String,
    ) -> Result<bool, ClientError> {
        in_runtime(async move { Ok(self.app.report_and_decline(&room_id, &reason).await?) }).await
    }

    /// Declines an invitation and ignores who sent it.
    pub async fn decline_and_ignore(self: Arc<Self>, room_id: String) -> Result<(), ClientError> {
        in_runtime(async move { Ok(self.app.decline_and_ignore(&room_id).await?) }).await
    }

    /// Ignores someone in every room, or stops ignoring them.
    pub async fn set_ignored(
        self: Arc<Self>,
        user_id: String,
        ignored: bool,
    ) -> Result<(), ClientError> {
        in_runtime(async move { Ok(self.app.set_ignored(&user_id, ignored).await?) }).await
    }

    /// The people the user ignores, by name; to be asked again after `set_ignored`.
    pub async fn ignored_people(self: Arc<Self>) -> Result<Vec<Person>, ClientError> {
        in_runtime(async move { Ok(self.app.ignored_people().await?) }).await
    }

    /// Where a link leads, if it is a link to a person, a room or a message in Matrix.
    pub async fn link_target(
        self: Arc<Self>,
        link: String,
    ) -> Result<Option<LinkTarget>, ClientError> {
        in_runtime(async move { Ok(self.app.link_target(&link).await?) }).await
    }

    /// Moving pictures at Giphy for what is sought, or the ones much used right now.
    pub async fn gif_search(
        self: Arc<Self>,
        key: String,
        sought: String,
    ) -> Result<Vec<Gif>, ClientError> {
        in_runtime(async move { Ok(self.app.gif_search(&key, &sought).await?) }).await
    }

    /// The bytes of a picture at Giphy.
    pub async fn gif_bytes(self: Arc<Self>, url: String) -> Result<Vec<u8>, ClientError> {
        in_runtime(async move { Ok(self.app.gif_bytes(&url).await?) }).await
    }

    /// The packs of pictures that can be sent as stickers in a room.
    pub async fn image_packs(
        self: Arc<Self>,
        room_id: String,
    ) -> Result<Vec<ImagePack>, ClientError> {
        in_runtime(async move { Ok(self.app.image_packs(&room_id).await?) }).await
    }

    /// What the user tells others: read receipts for everyone, and being seen online.
    pub async fn privacy(self: Arc<Self>) -> Privacy {
        in_runtime(async move { self.app.privacy().await }).await
    }

    /// Changes what the user tells others, on every smaltino device of the account.
    pub async fn set_privacy(self: Arc<Self>, privacy: Privacy) -> Result<(), ClientError> {
        in_runtime(async move { Ok(self.app.set_privacy(privacy).await?) }).await
    }

    /// How present someone is; null where their server will not say.
    pub async fn presence_of(
        self: Arc<Self>,
        user_id: String,
    ) -> Result<Option<Presence>, ClientError> {
        in_runtime(async move { Ok(self.app.presence_of(&user_id).await?) }).await
    }

    /// The threads of a room, those with the latest answers first.
    pub async fn room_threads(
        self: Arc<Self>,
        room_id: String,
    ) -> Result<Vec<RoomThread>, ClientError> {
        in_runtime(async move { Ok(self.app.room_threads(&room_id).await?) }).await
    }

    /// The packs of emoji of one's own (custom emoji) that can be written in a room, as
    /// `:name:`, or reacted with.
    pub async fn emoticon_packs(
        self: Arc<Self>,
        room_id: String,
    ) -> Result<Vec<ImagePack>, ClientError> {
        in_runtime(async move { Ok(self.app.emoticon_packs(&room_id).await?) }).await
    }

    pub async fn emoji_permissions(
        self: Arc<Self>,
        room_id: String,
    ) -> Result<EmojiPermissions, ClientError> {
        in_runtime(async move { Ok(self.app.emoji_permissions(&room_id).await?) }).await
    }

    pub async fn preview_emoji_zip(
        self: Arc<Self>,
        room_id: String,
        bytes: Vec<u8>,
    ) -> Result<EmojiZipPreview, ClientError> {
        in_runtime(async move { Ok(self.app.preview_emoji_zip(&room_id, &bytes).await?) }).await
    }

    pub async fn preview_emoji_files(
        self: Arc<Self>,
        room_id: String,
        files: Vec<EmojiFile>,
    ) -> Result<EmojiZipPreview, ClientError> {
        in_runtime(async move { Ok(self.app.preview_emoji_files(&room_id, files).await?) }).await
    }

    pub async fn export_emoji_zip(
        self: Arc<Self>,
        room_id: Option<String>,
        key: String,
    ) -> Result<Vec<u8>, ClientError> {
        in_runtime(async move { Ok(self.app.export_emoji_zip(room_id.as_deref(), &key).await?) })
            .await
    }

    pub async fn import_emoji_zip(
        self: Arc<Self>,
        room_id: String,
        pack_name: String,
        bytes: Vec<u8>,
        names: Vec<String>,
    ) -> Result<u32, ClientError> {
        in_runtime(async move {
            Ok(self
                .app
                .import_emoji_zip(&room_id, &pack_name, &bytes, &names)
                .await?)
        })
        .await
    }

    pub async fn import_emoji_files(
        self: Arc<Self>,
        room_id: String,
        pack_name: String,
        files: Vec<EmojiFile>,
        names: Vec<String>,
    ) -> Result<u32, ClientError> {
        in_runtime(async move {
            Ok(self
                .app
                .import_emoji_files(&room_id, &pack_name, files, &names)
                .await?)
        })
        .await
    }

    /// The packs a room holds itself, each with all its pictures (emoji and stickers
    /// alike), for its info, and whether the user may change them. See `App::room_packs`.
    pub async fn room_packs(self: Arc<Self>, room_id: String) -> Result<HeldPacks, ClientError> {
        in_runtime(async move { Ok(self.app.room_packs(&room_id).await?) }).await
    }

    /// Makes a pack in a room, with no pictures yet; its key. See `App::make_pack`.
    pub async fn make_pack(
        self: Arc<Self>,
        room_id: String,
        details: PackDetails,
    ) -> Result<String, ClientError> {
        in_runtime(async move { Ok(self.app.make_pack(&room_id, details).await?) }).await
    }

    /// Uploads a picture to stand for a pack: its `mxc://` address, for `PackDetails`.
    pub async fn upload_pack_picture(
        self: Arc<Self>,
        room_id: String,
        bytes: Vec<u8>,
    ) -> Result<String, ClientError> {
        in_runtime(async move { Ok(self.app.upload_pack_picture(&room_id, bytes).await?) }).await
    }

    /// Changes what a pack says of itself, not its pictures. See `App::change_pack`.
    pub async fn change_pack(
        self: Arc<Self>,
        room_id: String,
        key: String,
        details: PackDetails,
    ) -> Result<(), ClientError> {
        in_runtime(async move { Ok(self.app.change_pack(&room_id, &key, details).await?) }).await
    }

    /// Deletes a pack of a room, for everyone. See `App::delete_pack`.
    pub async fn delete_pack(
        self: Arc<Self>,
        room_id: String,
        key: String,
    ) -> Result<(), ClientError> {
        in_runtime(async move { Ok(self.app.delete_pack(&room_id, &key).await?) }).await
    }

    /// The room behind a link with its packs, as far as they can be seen; joins nothing.
    /// See `App::packs_behind`.
    pub async fn packs_behind(self: Arc<Self>, link: String) -> Result<LinkedPacks, ClientError> {
        in_runtime(async move { Ok(self.app.packs_behind(&link).await?) }).await
    }

    /// Has packs of a room the user is in with them in every room. See `App::add_packs`.
    pub async fn add_packs(
        self: Arc<Self>,
        room_id: String,
        keys: Vec<String>,
    ) -> Result<(), ClientError> {
        in_runtime(async move { Ok(self.app.add_packs(&room_id, &keys).await?) }).await
    }

    /// The server that would be asked for its emoji, by what was typed so far; asks nothing.
    /// See `App::emoji_server`.
    #[allow(clippy::needless_pass_by_value)] // (uniffi hands over owned strings)
    pub fn emoji_server(&self, typed: String) -> Option<String> {
        self.app.emoji_server(&typed)
    }

    /// The emoji of a Mastodon server, asked of it. See `App::server_emoji`.
    pub async fn server_emoji(
        self: Arc<Self>,
        server: String,
    ) -> Result<ServerEmojiList, ClientError> {
        in_runtime(async move { Ok(self.app.server_emoji(&server).await?) }).await
    }

    /// The picture of one of them. See `App::server_emoji_picture`.
    pub async fn server_emoji_picture(
        self: Arc<Self>,
        url: String,
    ) -> Result<Vec<u8>, ClientError> {
        in_runtime(async move { Ok(self.app.server_emoji_picture(&url).await?) }).await
    }

    /// Takes some of them along, into a new pack of a room or into the user's own; `listener`
    /// is told how far it is. Stopped by `stopper` before all pictures are there, it writes
    /// nothing; `stop` says whether it came in time. See `App::bring_server_emoji`.
    pub async fn bring_server_emoji(
        self: Arc<Self>,
        room_id: Option<String>,
        title: String,
        server: String,
        emoji: Vec<ServerEmoji>,
        listener: Arc<dyn BringingListener>,
        stopper: Arc<Stopper>,
    ) -> Result<Brought, ClientError> {
        in_runtime(async move {
            let told: smaltino_core::Callback<smaltino_core::Bringing> =
                Box::new(move |progress| listener.on_progress(progress));
            let (room, stopper) = (room_id.as_deref(), &stopper.0);
            Ok(self
                .app
                .bring_server_emoji(room, &title, &server, emoji, told, stopper)
                .await?)
        })
        .await
    }

    /// The sticker pack behind a link of Signal's, asked of it. See `App::signal_pack`.
    pub async fn signal_pack(self: Arc<Self>, link: String) -> Result<SignalPack, ClientError> {
        in_runtime(async move { Ok(self.app.signal_pack(&link).await?) }).await
    }

    /// The picture of one of its stickers. See `App::signal_sticker`.
    pub async fn signal_sticker(
        self: Arc<Self>,
        link: String,
        id: u32,
    ) -> Result<Vec<u8>, ClientError> {
        in_runtime(async move { Ok(self.app.signal_sticker(&link, id).await?) }).await
    }

    /// Makes a pack of it, a new one of a room or in the user's own; `listener` and `stopper`:
    /// as for `bring_server_emoji`. See `App::bring_signal_pack`.
    pub async fn bring_signal_pack(
        self: Arc<Self>,
        room_id: Option<String>,
        title: String,
        link: String,
        listener: Arc<dyn BringingListener>,
        stopper: Arc<Stopper>,
    ) -> Result<Brought, ClientError> {
        in_runtime(async move {
            let told: smaltino_core::Callback<smaltino_core::Bringing> =
                Box::new(move |progress| listener.on_progress(progress));
            let (room, stopper) = (room_id.as_deref(), &stopper.0);
            Ok(self
                .app
                .bring_signal_pack(room, &title, &link, told, stopper)
                .await?)
        })
        .await
    }

    /// Uploads a picture into a pack of a room; resolves to the name it got there. A large one
    /// is made smaller first; one that cannot go into a pack is refused (`PictureRefused`), in
    /// words that name it as its `file` is called, where the user knows one.
    #[uniffi::method(default(file = None))]
    pub async fn add_to_pack(
        self: Arc<Self>,
        room_id: String,
        key: String,
        name: String,
        bytes: Vec<u8>,
        usage: PackUse,
        file: Option<String>,
    ) -> Result<String, ClientError> {
        in_runtime(async move {
            let added = self
                .app
                .add_to_pack(&room_id, &key, &name, bytes, usage)
                .await;
            Ok(added.map_err(|e| e.of_file(file))?)
        })
        .await
    }

    /// As `add_to_pack`, beside the pictures that are there: a name that is taken gets a
    /// number. Resolves to the name it got.
    #[uniffi::method(default(file = None))]
    pub async fn fill_pack(
        self: Arc<Self>,
        room_id: String,
        key: String,
        name: String,
        bytes: Vec<u8>,
        file: Option<String>,
    ) -> Result<String, ClientError> {
        in_runtime(async move {
            let added = self.app.fill_pack(&room_id, &key, &name, bytes).await;
            Ok(added.map_err(|e| e.of_file(file))?)
        })
        .await
    }

    /// Uploads a picture, for a pack, called `name`: resolves to what the pack is to hold of
    /// it, for `put_in_own_pack`. Made smaller or refused as by `add_to_pack`.
    #[uniffi::method(default(file = None))]
    pub async fn upload_for_pack(
        self: Arc<Self>,
        name: String,
        bytes: Vec<u8>,
        file: Option<String>,
    ) -> Result<PackImage, ClientError> {
        in_runtime(async move {
            let uploaded = self.app.upload_for_pack(&name, bytes).await;
            Ok(uploaded.map_err(|e| e.of_file(file))?)
        })
        .await
    }

    /// Puts uploaded pictures into the user's own pack.
    pub async fn put_in_own_pack(
        self: Arc<Self>,
        images: Vec<PackImage>,
        attribution: Option<String>,
        usage: PackUse,
    ) -> Result<(), ClientError> {
        in_runtime(async move {
            Ok(self
                .app
                .put_in_own_pack(images, attribution.as_deref(), usage)
                .await?)
        })
        .await
    }

    /// Takes a picture out of the user's own pack.
    pub async fn remove_from_own_pack(self: Arc<Self>, name: String) -> Result<(), ClientError> {
        in_runtime(async move { Ok(self.app.remove_from_own_pack(&name).await?) }).await
    }

    /// Takes a picture out of a pack of a room.
    pub async fn remove_from_pack(
        self: Arc<Self>,
        room_id: String,
        key: String,
        name: String,
    ) -> Result<(), ClientError> {
        in_runtime(async move { Ok(self.app.remove_from_pack(&room_id, &key, &name).await?) }).await
    }

    /// Has a pack of a room with the user in every room, or only in its own.
    pub async fn set_pack_everywhere(
        self: Arc<Self>,
        room_id: String,
        key: String,
        on: bool,
    ) -> Result<(), ClientError> {
        in_runtime(async move { Ok(self.app.set_pack_everywhere(&room_id, &key, on).await?) }).await
    }

    /// Whether the room directory shows rooms marked for adults, kept with the account.
    pub async fn adult_rooms_shown(self: Arc<Self>) -> bool {
        in_runtime(async move { self.app.adult_rooms_shown().await }).await
    }

    /// Shows rooms marked for adults in the directory, or leaves them out, on every device.
    pub async fn set_adult_rooms_shown(self: Arc<Self>, shown: bool) -> Result<(), ClientError> {
        in_runtime(async move { Ok(self.app.set_adult_rooms_shown(shown).await?) }).await
    }

    /// The rooms a homeserver lists as public: see `App::public_rooms`.
    pub async fn public_rooms(
        self: Arc<Self>,
        sought: Option<String>,
        server: Option<String>,
    ) -> Result<Vec<PublicRoom>, ClientError> {
        in_runtime(async move {
            Ok(self
                .app
                .public_rooms(sought.as_deref(), server.as_deref())
                .await?)
        })
        .await
    }

    /// The rooms of a space, joined or not: see `App::space_rooms`.
    pub async fn space_rooms(
        self: Arc<Self>,
        space_id: String,
    ) -> Result<Vec<PublicRoom>, ClientError> {
        in_runtime(async move { Ok(self.app.space_rooms(&space_id).await?) }).await
    }

    /// What a space holds itself, a part at a time: see `App::space_home`.
    pub async fn space_home(
        self: Arc<Self>,
        space_id: String,
        more: Option<String>,
    ) -> Result<SpaceHome, ClientError> {
        in_runtime(async move {
            self.app
                .space_home(&space_id, more.as_deref())
                .await
                .map_err(account_error)
        })
        .await
    }

    /// Lists a room the user is in already in a space: see `App::add_room_to_space`.
    pub async fn add_room_to_space(
        self: Arc<Self>,
        space_id: String,
        room_id: String,
    ) -> Result<(), ClientError> {
        in_runtime(async move {
            self.app
                .add_room_to_space(&space_id, &room_id)
                .await
                .map_err(account_error)
        })
        .await
    }

    /// Takes a room or a space out of a space: see `App::remove_room_from_space`.
    pub async fn remove_room_from_space(
        self: Arc<Self>,
        space_id: String,
        room_id: String,
    ) -> Result<(), ClientError> {
        in_runtime(async move {
            self.app
                .remove_room_from_space(&space_id, &room_id)
                .await
                .map_err(account_error)
        })
        .await
    }

    /// What leaving a space would mean, and what can be left along with it.
    pub async fn space_leaving(
        self: Arc<Self>,
        space_id: String,
    ) -> Result<SpaceLeaving, ClientError> {
        in_runtime(async move {
            self.app
                .space_leaving(&space_id)
                .await
                .map_err(account_error)
        })
        .await
    }

    /// Leaves a space, and with it exactly the rooms given: see `App::leave_space`.
    pub async fn leave_space(
        self: Arc<Self>,
        space_id: String,
        room_ids: Vec<String>,
    ) -> Result<SpaceDeparture, ClientError> {
        in_runtime(async move {
            self.app
                .leave_space(&space_id, &room_ids)
                .await
                .map_err(account_error)
        })
        .await
    }

    /// Joins a room by its address or ID, and returns its ID.
    pub async fn join(self: Arc<Self>, address: String) -> Result<String, ClientError> {
        in_runtime(async move { self.app.join(&address).await.map_err(account_error) }).await
    }

    /// What can be told of a room before it is joined, by its address or ID.
    pub async fn room_preview(
        self: Arc<Self>,
        address: String,
    ) -> Result<RoomPreview, ClientError> {
        in_runtime(async move { Ok(self.app.room_preview(&address).await?) }).await
    }

    /// What the user hears of across the account.
    pub async fn hearing(self: Arc<Self>) -> Result<Hearing, ClientError> {
        in_runtime(async move { Ok(self.app.hearing().await?) }).await
    }

    /// Refresh pinned previews now and after changes to the ignore list.
    pub async fn subscribe_pin_visibility(
        self: Arc<Self>,
        listener: Arc<dyn PinVisibilityListener>,
    ) -> Arc<Subscription> {
        in_runtime(async move {
            Subscription::new(self.app.subscribe_pin_visibility(Box::new(move |revision| {
                listener.on_update(revision);
            })))
        })
        .await
    }

    /// Tells `listener` whenever a room's pinned messages are to be asked for anew: another is
    /// pinned, or one of them was deleted or corrected, however far back it lies.
    pub async fn subscribe_pin_changes(
        self: Arc<Self>,
        room_id: String,
        listener: Arc<dyn PinChangesListener>,
    ) -> Result<Arc<Subscription>, ClientError> {
        in_runtime(async move {
            Ok(Subscription::new(self.app.subscribe_pin_changes(
                &room_id,
                Box::new(move |number| listener.on_change(number)),
            )?))
        })
        .await
    }

    /// Tells `listener` what the user hears of across the account, now and on every change.
    pub async fn subscribe_hearing(
        self: Arc<Self>,
        listener: Arc<dyn HearingListener>,
    ) -> Arc<Subscription> {
        in_runtime(async move {
            Subscription::new(
                self.app
                    .subscribe_hearing(Box::new(move |hearing| listener.on_update(hearing)))
                    .await,
            )
        })
        .await
    }

    /// Chooses what is heard of in conversations of two, or in groups.
    pub async fn set_default_hearing(
        self: Arc<Self>,
        one_to_one: bool,
        how: Notifying,
    ) -> Result<Hearing, ClientError> {
        in_runtime(async move { Ok(self.app.set_default_hearing(one_to_one, how).await?) }).await
    }

    /// Whether messages to everyone in a room ("@room") are heard of.
    pub async fn set_room_mentions_heard(
        self: Arc<Self>,
        on: bool,
    ) -> Result<Hearing, ClientError> {
        in_runtime(async move { Ok(self.app.set_room_mentions_heard(on).await?) }).await
    }

    /// Whether invitations are heard of.
    pub async fn set_invitations_heard(self: Arc<Self>, on: bool) -> Result<Hearing, ClientError> {
        in_runtime(async move { Ok(self.app.set_invitations_heard(on).await?) }).await
    }

    /// Adds a word that is heard of wherever it is said.
    pub async fn add_keyword(self: Arc<Self>, keyword: String) -> Result<Hearing, ClientError> {
        in_runtime(async move { Ok(self.app.add_keyword(&keyword).await?) }).await
    }

    /// Takes a word out of those that are heard of.
    pub async fn remove_keyword(self: Arc<Self>, keyword: String) -> Result<Hearing, ClientError> {
        in_runtime(async move { Ok(self.app.remove_keyword(&keyword).await?) }).await
    }

    /// Lifts a ban.
    pub async fn unban_member(
        self: Arc<Self>,
        room_id: String,
        user_id: String,
    ) -> Result<(), ClientError> {
        in_runtime(async move { Ok(self.app.unban_member(&room_id, &user_id).await?) }).await
    }

    /// How someone stands to a room, in it or not.
    pub async fn standing(
        self: Arc<Self>,
        room_id: String,
        user_id: String,
    ) -> Result<Standing, ClientError> {
        in_runtime(async move { Ok(self.app.standing(&room_id, &user_id).await?) }).await
    }

    pub fn subscribe_security(&self, listener: Arc<dyn SecurityListener>) -> Arc<Subscription> {
        let _runtime = RUNTIME.enter();
        Subscription::new(
            self.app
                .subscribe_security(Box::new(move |security| listener.on_change(security))),
        )
    }

    /// Creates a recovery key and returns it, to be shown once for the user to keep.
    pub async fn new_recovery_key(self: Arc<Self>) -> Result<String, ClientError> {
        in_runtime(async move { self.app.new_recovery_key().await.map_err(account_error) }).await
    }

    /// Verifies this device with the recovery key and unlocks the message history.
    pub async fn recover(self: Arc<Self>, recovery_key: String) -> Result<(), ClientError> {
        in_runtime(async move { self.app.recover(&recovery_key).await.map_err(account_error) })
            .await
    }

    /// Says what signing this device out would cost, for the question asked before it.
    pub async fn sign_out_risk(self: Arc<Self>) -> SignOutRisk {
        in_runtime(async move { self.app.sign_out_risk().await }).await
    }

    /// Says whether this is the account's recovery key, without using it.
    pub async fn check_recovery_key(
        self: Arc<Self>,
        recovery_key: String,
    ) -> Result<bool, ClientError> {
        in_runtime(async move {
            self.app
                .check_recovery_key(&recovery_key)
                .await
                .map_err(account_error)
        })
        .await
    }

    /// Begins giving the account a new identity, when nothing is left to prove the old one
    /// with; says what it waits for, if anything.
    pub async fn reset_identity(self: Arc<Self>) -> Result<IdentityReset, ClientError> {
        in_runtime(async move { self.app.reset_identity().await.map_err(account_error) }).await
    }

    /// Finishes a reset of the identity: with the password, or once approved at the server.
    pub async fn confirm_identity_reset(
        self: Arc<Self>,
        password: Option<String>,
    ) -> Result<(), ClientError> {
        in_runtime(async move {
            self.app
                .confirm_identity_reset(password)
                .await
                .map_err(account_error)
        })
        .await
    }

    /// Gives up a reset of the identity that waited.
    pub async fn cancel_identity_reset(self: Arc<Self>) {
        in_runtime(async move { self.app.cancel_identity_reset().await }).await;
    }

    /// Has the server call this device `name`: see `App::name_device`.
    pub async fn name_device(self: Arc<Self>, name: String, new: bool) {
        in_runtime(async move { self.app.name_device(&name, new).await }).await;
    }

    pub fn subscribe_devices(&self, listener: Arc<dyn DevicesListener>) -> Arc<Subscription> {
        let _runtime = RUNTIME.enter();
        Subscription::new(
            self.app
                .subscribe_devices(Box::new(move |devices| listener.on_update(devices))),
        )
    }

    /// Offers to verify one of the account's other devices, by a code or the emoji.
    pub async fn request_verification_of(
        self: Arc<Self>,
        device_id: String,
    ) -> Result<(), ClientError> {
        in_runtime(async move { Ok(self.app.request_verification_of(&device_id).await?) }).await
    }

    /// Signs other devices of the account out, all at once; the server wants the account's
    /// password.
    pub async fn sign_out_devices(
        self: Arc<Self>,
        device_ids: Vec<String>,
        password: String,
    ) -> Result<(), ClientError> {
        in_runtime(async move {
            self.app
                .sign_out_devices(&device_ids, &password)
                .await
                .map_err(account_error)
        })
        .await
    }

    pub fn subscribe_verification(
        &self,
        listener: Arc<dyn VerificationListener>,
    ) -> Arc<Subscription> {
        let _runtime = RUNTIME.enter();
        Subscription::new(
            self.app
                .subscribe_verification(Box::new(move |stage| listener.on_change(stage))),
        )
    }

    /// Whether this device can scan a code that another one shows, that is, has a camera:
    /// not until the app says so.
    pub fn set_scans_codes(&self, can: bool) {
        self.app.set_scans_codes(can);
    }

    /// Asks the account's other devices to verify this one.
    pub async fn request_verification(self: Arc<Self>) -> Result<(), ClientError> {
        in_runtime(async move { Ok(self.app.request_verification().await?) }).await
    }

    /// Asks another person to verify with this account; the request travels in the direct
    /// chat with them, started if there is none.
    pub async fn request_verification_of_person(
        self: Arc<Self>,
        user_id: String,
    ) -> Result<(), ClientError> {
        in_runtime(async move { Ok(self.app.request_verification_of_person(&user_id).await?) })
            .await
    }

    /// Accepts another device's request to verify.
    pub async fn accept_verification(self: Arc<Self>) -> Result<(), ClientError> {
        in_runtime(async move { Ok(self.app.accept_verification().await?) }).await
    }

    /// With the choice between a code and the emoji on screen: the emoji, on both devices.
    pub async fn compare_emoji_instead(self: Arc<Self>) -> Result<(), ClientError> {
        in_runtime(async move { Ok(self.app.compare_emoji_instead().await?) }).await
    }

    /// A QR code scanned to verify with, as the bytes in it. `false`: it has nothing to do
    /// with this, go on scanning. `true`: dealt with, and the stage says how.
    pub async fn scan_verification_code(
        self: Arc<Self>,
        code: Vec<u8>,
    ) -> Result<bool, ClientError> {
        in_runtime(async move { Ok(self.app.scan_verification_code(&code).await?) }).await
    }

    /// The other device says it worked, now that it has scanned the code shown here.
    pub async fn confirm_code_scanned(self: Arc<Self>) -> Result<(), ClientError> {
        in_runtime(async move { Ok(self.app.confirm_code_scanned().await?) }).await
    }

    /// The other device does not say so: another one may have scanned the code.
    pub async fn deny_code_scanned(self: Arc<Self>) -> Result<(), ClientError> {
        in_runtime(async move { Ok(self.app.deny_code_scanned().await?) }).await
    }

    /// The user says both devices show the same.
    pub async fn confirm_verification(self: Arc<Self>) -> Result<(), ClientError> {
        in_runtime(async move { Ok(self.app.confirm_verification().await?) }).await
    }

    /// The user says the devices show different things.
    pub async fn reject_verification(self: Arc<Self>) -> Result<(), ClientError> {
        in_runtime(async move { Ok(self.app.reject_verification().await?) }).await
    }

    /// Cancels a verification that is going on and clears its outcome.
    pub async fn end_verification(self: Arc<Self>) {
        in_runtime(async move {
            self.app.end_verification().await;
        })
        .await;
    }

    /// Signs this device out. The session string is worthless afterwards.
    pub async fn logout(self: Arc<Self>) -> Result<(), ClientError> {
        in_runtime(async move { Ok(self.app.logout().await?) }).await
    }
}

/// This device in a call.
#[derive(uniffi::Object)]
pub struct Call {
    handle: Mutex<Option<Arc<CallHandle>>>,
}

impl Call {
    fn handle(&self) -> Result<Arc<CallHandle>, ClientError> {
        self.handle
            .lock()
            .ok()
            .and_then(|handle| handle.clone())
            .ok_or_else(|| {
                ClientError::from(smaltino_core::Error::Call(smaltino_core::words::t(
                    "the call is over",
                )))
            })
    }
}

#[uniffi::export]
impl Call {
    /// Where our own media goes: the SFU's address and a token for it.
    pub async fn own_sfu(self: Arc<Self>) -> Result<CallSfu, ClientError> {
        in_runtime(async move { Ok(self.handle()?.own_sfu().await?) }).await
    }

    /// Where the media of a member comes from, if it is on an SFU that can be got into. One
    /// this device may not use (on plain HTTP elsewhere) fails as `MemberNotSecure`.
    pub async fn sfu_of(
        self: Arc<Self>,
        member_id: String,
    ) -> Result<Option<CallSfu>, ClientError> {
        in_runtime(async move { Ok(self.handle()?.sfu_of(&member_id).await?) }).await
    }

    /// Tells whom the SFU has besides this device, by the identities they go by there: all of
    /// them, at every change; none while this device is not connected to it itself. Someone
    /// whose membership goes while the SFU has them is waited for (`CallUpdate::Members`).
    pub fn at_sfu(&self, identities: Option<Vec<String>>) {
        if let Ok(handle) = self.handle() {
            handle.at_sfu(identities);
        }
    }

    /// Raises our hand in the call, or lowers it.
    pub async fn set_hand(self: Arc<Self>, raised: bool) -> Result<(), ClientError> {
        in_runtime(async move { Ok(self.handle()?.set_hand(raised).await?) }).await
    }

    /// Shows an emoji to everybody in the call for a moment.
    pub async fn react(self: Arc<Self>, emoji: String) -> Result<(), ClientError> {
        in_runtime(async move { Ok(self.handle()?.react(&emoji).await?) }).await
    }

    /// Leaves the call; the listener is told when that is done.
    pub fn leave(&self) {
        if let Ok(handle) = self.handle() {
            handle.leave();
        }
    }
}

/// An open room.
#[derive(uniffi::Object)]
pub struct Timeline {
    handle: TimelineHandle,
}

#[uniffi::export]
impl Timeline {
    pub async fn send_text(self: Arc<Self>, text: String) -> Result<(), ClientError> {
        in_runtime(async move { Ok(self.handle.send_text(&text).await?) }).await
    }

    /// Sends a text message that points at people; with `preview`, what the sender chose
    /// for the preview of its link (one sent along, or none wanted).
    #[uniffi::method(default(preview = None))]
    pub async fn send_message(
        self: Arc<Self>,
        text: String,
        mentions: Vec<Mention>,
        preview: Option<OutgoingPreview>,
    ) -> Result<(), ClientError> {
        in_runtime(async move {
            Ok(self
                .handle
                .send_message_with_preview(&text, &mentions, preview.as_ref())
                .await?)
        })
        .await
    }

    /// Sends a text answer to the message with the given item `id`; `preview` as in
    /// `send_message`.
    #[uniffi::method(default(preview = None))]
    pub async fn send_reply(
        self: Arc<Self>,
        to: String,
        text: String,
        mentions: Vec<Mention>,
        preview: Option<OutgoingPreview>,
    ) -> Result<(), ClientError> {
        in_runtime(async move {
            Ok(self
                .handle
                .send_reply_with_preview(&to, &text, &mentions, preview.as_ref())
                .await?)
        })
        .await
    }

    /// A `matrix.to` link to a message, to give to others.
    pub async fn permalink(self: Arc<Self>, id: String) -> Result<String, ClientError> {
        in_runtime(async move { Ok(self.handle.permalink(&id).await?) }).await
    }

    /// Every version of a message, oldest first: as it was sent, then each correction.
    pub async fn edit_history(
        self: Arc<Self>,
        id: String,
    ) -> Result<Vec<MessageVersion>, ClientError> {
        in_runtime(async move { Ok(self.handle.edit_history(&id).await?) }).await
    }

    /// For developer mode: a message's source, as the server sent it and decrypted.
    pub async fn event_source(self: Arc<Self>, id: String) -> Result<EventSource, ClientError> {
        in_runtime(async move { Ok(self.handle.event_source(&id).await?) }).await
    }

    /// Sends a message on to another room the user is in.
    pub async fn forward(
        self: Arc<Self>,
        id: String,
        to_room_id: String,
    ) -> Result<(), ClientError> {
        in_runtime(async move { Ok(self.handle.forward(&id, &to_room_id).await?) }).await
    }

    /// Forwards messages, in the order given, to each of several rooms, side by side, after
    /// `words` of the user's own where those say something: `listener` is told how it went in
    /// each, as each one's outcome comes; all of them at the end, in the order of `room_ids`
    /// (`TimelineHandle::forward_to_rooms_telling`).
    pub async fn forward_to_rooms(
        self: Arc<Self>,
        ids: Vec<String>,
        room_ids: Vec<String>,
        words: Option<String>,
        listener: Arc<dyn SentToListener>,
    ) -> Result<Vec<smaltino_core::SentTo>, ClientError> {
        in_runtime(async move {
            let told: smaltino_core::Callback<smaltino_core::SentTo> =
                Box::new(move |sent| listener.on_sent(sent));
            let words = words.as_deref();
            let queued = Box::new(|()| {});
            Ok(self
                .handle
                .forward_to_rooms_telling(&ids, &room_ids, words, told, queued)
                .await)
        })
        .await
    }

    /// Reports a message to those who run the homeserver.
    pub async fn report(
        self: Arc<Self>,
        id: String,
        reason: Option<String>,
    ) -> Result<(), ClientError> {
        in_runtime(async move { Ok(self.handle.report(&id, reason.as_deref()).await?) }).await
    }

    /// Whether the reader has the end of the conversation before them, the app in front:
    /// nothing that comes in then is marked as new.
    pub fn watching(&self, watching: bool) {
        self.handle.watching(watching);
    }

    /// Notes that the conversation was read up to this event and is being left.
    pub async fn mark_left_at(self: Arc<Self>, event_id: String) -> Result<(), ClientError> {
        in_runtime(async move { Ok(self.handle.mark_left_at(&event_id).await?) }).await
    }

    /// Tries once more to send a message that could not be sent.
    pub async fn retry(self: Arc<Self>, id: String) -> Result<(), ClientError> {
        in_runtime(async move { Ok(self.handle.retry(&id).await?) }).await
    }

    /// Sends a picture of a pack as a sticker.
    pub async fn send_sticker(self: Arc<Self>, image: PackImage) -> Result<(), ClientError> {
        in_runtime(async move { Ok(self.handle.send_sticker(image).await?) }).await
    }

    /// Votes in a poll, for the answers with these IDs; with none, takes the vote back.
    pub async fn vote(
        self: Arc<Self>,
        id: String,
        answers: Vec<String>,
    ) -> Result<(), ClientError> {
        in_runtime(async move { Ok(self.handle.vote(&id, answers).await?) }).await
    }

    /// Asks a poll: a question and two to twenty answers; several may be chosen, or who
    /// chose what kept hidden until it has ended.
    #[uniffi::method(default(reply_to = None))]
    pub async fn send_poll(
        self: Arc<Self>,
        question: String,
        answers: Vec<String>,
        several: bool,
        hidden: bool,
        reply_to: Option<String>,
    ) -> Result<(), ClientError> {
        in_runtime(async move {
            Ok(self
                .handle
                .send_poll_to(&question, &answers, several, hidden, reply_to.as_deref())
                .await?)
        })
        .await
    }

    /// Changes the user's own poll before anyone votes or the poll ends. The server is asked
    /// whether anybody has: one that is not reached, or refuses, is told apart
    /// (`account_error`), and nothing is changed.
    pub async fn edit_poll(
        self: Arc<Self>,
        id: String,
        question: String,
        answers: Vec<String>,
        several: bool,
        hidden: bool,
    ) -> Result<(), ClientError> {
        in_runtime(async move {
            self.handle
                .edit_poll(&id, &question, &answers, several, hidden)
                .await
                .map_err(account_error)
        })
        .await
    }

    /// Sends a place: where the user is (`where_i_am`), or a pin placed on the map; in
    /// degrees, with how far off it may be in metres, described in words or not.
    #[uniffi::method(default(reply_to = None))]
    pub async fn send_location(
        self: Arc<Self>,
        latitude: f64,
        longitude: f64,
        uncertainty: Option<f64>,
        description: Option<String>,
        where_i_am: bool,
        reply_to: Option<String>,
    ) -> Result<(), ClientError> {
        in_runtime(async move {
            Ok(self
                .handle
                .send_location_to(
                    latitude,
                    longitude,
                    uncertainty,
                    description,
                    where_i_am,
                    reply_to.as_deref(),
                )
                .await?)
        })
        .await
    }

    /// Ends a poll.
    pub async fn end_poll(self: Arc<Self>, id: String) -> Result<(), ClientError> {
        in_runtime(async move { Ok(self.handle.end_poll(&id).await?) }).await
    }

    /// Replaces the text of one of the user's own messages, or the caption of a file;
    /// `preview` as in `send_message` (without one, a preview the message had stays where
    /// its link does).
    #[uniffi::method(default(preview = None))]
    pub async fn edit(
        self: Arc<Self>,
        id: String,
        text: String,
        preview: Option<OutgoingPreview>,
    ) -> Result<(), ClientError> {
        in_runtime(async move {
            Ok(self
                .handle
                .edit_with_preview(&id, &text, preview.as_ref())
                .await?)
        })
        .await
    }

    /// Adds the user's reaction to a message, or takes it back if it is there.
    pub async fn toggle_reaction(
        self: Arc<Self>,
        id: String,
        key: String,
    ) -> Result<(), ClientError> {
        in_runtime(async move { Ok(self.handle.toggle_reaction(&id, &key).await?) }).await
    }

    /// Toggles a reaction chosen from an emoji pack, with its name.
    pub async fn toggle_custom_reaction(
        self: Arc<Self>,
        id: String,
        key: String,
        shortcode: String,
    ) -> Result<(), ClientError> {
        in_runtime(async move {
            Ok(self
                .handle
                .toggle_custom_reaction(&id, &key, &shortcode)
                .await?)
        })
        .await
    }

    /// Deletes a message for everyone.
    pub async fn delete_message(self: Arc<Self>, id: String) -> Result<(), ClientError> {
        in_runtime(async move { Ok(self.handle.delete(&id).await?) }).await
    }

    /// Deletes a sent message with a reason visible to the room, if supplied.
    pub async fn delete_message_with_reason(
        self: Arc<Self>,
        id: String,
        reason: String,
    ) -> Result<(), ClientError> {
        in_runtime(async move { Ok(self.handle.delete_with_reason(&id, Some(&reason)).await?) })
            .await
    }

    /// Sends a picture, a video, sound or any other file.
    #[uniffi::method(default(reply_to = None))]
    pub async fn send_file(
        self: Arc<Self>,
        file: Attachment,
        reply_to: Option<String>,
    ) -> Result<(), ClientError> {
        in_runtime(async move { Ok(self.handle.send_file_to(file, reply_to.as_deref()).await?) })
            .await
    }

    /// Loads up to `count` older events. Returns true once the beginning of the room has
    /// been reached.
    pub async fn paginate_backwards(self: Arc<Self>, count: u16) -> Result<bool, ClientError> {
        in_runtime(async move { Ok(self.handle.paginate_backwards(count).await?) }).await
    }

    /// The event up to which the room was read when it was last left, if that is known.
    pub fn left_at(&self) -> Option<String> {
        self.handle.left_at()
    }

    /// Has the whole list sent again, as one `TimelineChange.Reset`: for a
    /// `TimelineChangeListener` whose list a change did not fit.
    pub fn resend(&self) {
        self.handle.resend();
    }

    /// Loads newer events, in a room opened at one of its events; true at the latest.
    pub async fn paginate_forwards(self: Arc<Self>, count: u16) -> Result<bool, ClientError> {
        in_runtime(async move { Ok(self.handle.paginate_forwards(count).await?) }).await
    }

    /// Tells the server that everything up to the newest event has been read.
    pub async fn mark_as_read(self: Arc<Self>) -> Result<(), ClientError> {
        in_runtime(async move { Ok(self.handle.mark_as_read().await?) }).await
    }
}

#[cfg(test)]
mod tests {
    use std::{
        future::Future,
        hint::black_box,
        pin::pin,
        sync::{
            Arc,
            atomic::{AtomicUsize, Ordering},
            mpsc,
        },
        task::{Context, Poll, Wake, Waker},
        thread::{self, Thread},
        time::Duration,
    };

    use super::in_runtime;

    /// Wakes the thread that waits for a call's answer.
    struct Unpark(Thread);

    impl Wake for Unpark {
        fn wake(self: Arc<Self>) {
            self.0.unpark();
        }
    }

    /// Asks as Swift does: from a thread with 512 KiB of stack that is none of tokio's, which
    /// polls the call when it is woken and does nothing else.
    fn asked_as_swift_does<T: Send + 'static>(
        call: impl Future<Output = T> + Send + 'static,
    ) -> thread::Result<T> {
        thread::Builder::new()
            .stack_size(512 * 1024)
            .spawn(move || {
                let mut call = pin!(call);
                let waker = Waker::from(Arc::new(Unpark(thread::current())));
                let mut context = Context::from_waker(&waker);
                loop {
                    if let Poll::Ready(answer) = call.as_mut().poll(&mut context) {
                        return answer;
                    }
                    thread::park();
                }
            })
            .unwrap()
            .join()
    }

    /// Goes `depth` calls deep, with 64 KiB of stack for each.
    // (The stack is what this measures.)
    #[allow(clippy::large_stack_arrays)]
    fn deep(depth: usize) -> usize {
        let mut room = [0u8; 64 * 1024];
        black_box(&mut room);
        if depth == 0 {
            return 0;
        }
        black_box(deep(depth - 1)) + usize::from(room[depth % room.len()] == 0)
    }

    /// A call is done on a thread of the core's runtime and not on the one that asks, which
    /// only waits: at the runtime's priority, on its stack. 4 MiB of stack in it is more than
    /// Swift's thread has, or a thread of tokio's own size (2 MiB): it would overflow either,
    /// and end this test with the rest.
    #[test]
    fn a_call_runs_on_the_runtime_with_a_main_threads_stack() {
        let (name, depth) = asked_as_swift_does(in_runtime(async {
            let name = thread::current().name().map(str::to_owned);
            (name, deep(64))
        }))
        .expect("no panic");
        assert_eq!(name.as_deref(), Some("smaltino-core"));
        assert_eq!(depth, 64);
    }

    /// A call that the app gives up (a Kotlin coroutine cancelled: the bindings drop it, as
    /// `rust_future_free` does) ends its work in the runtime, and lets go of what it held
    /// there.
    #[test]
    fn a_call_given_up_stops_its_work() {
        /// Says when it is let go of.
        struct Held(mpsc::Sender<()>);

        impl Drop for Held {
            fn drop(&mut self) {
                let _ = self.0.send(());
            }
        }

        let rounds = Arc::new(AtomicUsize::new(0));
        let (started, has_started) = mpsc::channel();
        let (let_go, was_let_go) = mpsc::channel();
        let counting = Arc::clone(&rounds);
        let call = in_runtime(async move {
            let _held = Held(let_go);
            loop {
                if counting.fetch_add(1, Ordering::SeqCst) == 0 {
                    started.send(()).unwrap();
                }
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        });
        // Asked once, from a thread that is none of tokio's, and given up while it works.
        thread::spawn(move || {
            let mut call = Box::pin(call);
            let waker = Waker::from(Arc::new(Unpark(thread::current())));
            assert!(
                call.as_mut()
                    .poll(&mut Context::from_waker(&waker))
                    .is_pending()
            );
            has_started
                .recv_timeout(Duration::from_secs(10))
                .expect("the call works");
            drop(call);
        })
        .join()
        .unwrap();
        was_let_go
            .recv_timeout(Duration::from_secs(10))
            .expect("what the call held is let go of");
        let after = rounds.load(Ordering::SeqCst);
        thread::sleep(Duration::from_millis(100));
        assert_eq!(rounds.load(Ordering::SeqCst), after, "the call works on");
    }

    /// A panic in a call reaches the app's call as before, when the call was polled there:
    /// the bindings hand it to the app as an error.
    #[test]
    fn a_panic_in_a_call_reaches_whoever_asked() {
        let panicked = asked_as_swift_does(in_runtime(async { panic!("the core gave up") }))
            .expect_err("the panic reaches the caller");
        assert_eq!(panicked.downcast_ref::<&str>(), Some(&"the core gave up"));
    }

    /// An `async` function here that does not wrap its body in `in_runtime` works in no
    /// app: it panics at the first use of tokio. Nor may anything come before the wrap,
    /// harmless as it may look: whatever is added there later runs outside the runtime
    /// too, and what it holds is dropped outside it. This file is short enough to read.
    #[test]
    fn every_async_function_runs_in_the_runtime() {
        let source = include_str!("lib.rs");
        // Put together here, so that this test does not find itself.
        let start = concat!("pub async", " fn ");
        let mut found = 0;
        let mut outside = Vec::new();
        for (at, _) in source.match_indices(start) {
            let rest = &source[at..];
            let body = &rest[rest.find('{').expect("a body")..];
            let name = &rest[start.len()..rest.find('(').expect("arguments")];
            if !body
                .trim_start_matches('{')
                .trim_start()
                .starts_with("in_runtime(async")
            {
                outside.push(name);
            }
            found += 1;
        }
        // All of them at once, not only the first.
        assert!(
            outside.is_empty(),
            "these do not wrap their whole body in `in_runtime`: {outside:?}"
        );
        assert!(
            found > 40,
            "only {found} async functions found: has their form changed?"
        );
    }
}
