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
    task::{Context, Poll, Wake, Waker},
};

use smaltino_core::{
    AccountState, Announcement, App, Attachment, CallHandle, CallSfu, CallUpdate, Commanded,
    Device, EmojiPermissions, EmojiZipPreview, EventSource, Gif, Hearing, History, IdentityChange,
    IdentityReset, ImagePack, JoinRequest, Joining, Levels, LinkPreview, LinkTarget, Mention,
    MessageVersion, Notifying, OutgoingPreview, PackImage, PackUse, Parental, Person, Pins,
    Presence, Privacy, PublicRoom, QrStep, Ring, Role, RoomDetails, RoomFiles, RoomList,
    RoomListFilter, RoomPolls, RoomPreview, RoomSettings, RoomSources, RoomThread, SearchAbilities,
    SearchFilter, SearchResults, Security, Session, SessionKeeper, SignInWays, SignOutRisk,
    Standing, Status, StoreConfig, SyncState, Tending, TimelineChange, TimelineHandle,
    TimelineItem, Verification,
};
use tokio::runtime::Runtime;

uniffi::setup_scaffolding!();

/// Runs all of the core's work. The app's threads only ask: a call that is not `async`
/// enters this runtime for as long as it takes, and an `async` call is wrapped in
/// [`in_runtime`]. So every listener is called from one of this runtime's threads, and so
/// is every answer to an `async` call that could not be given at once.
static RUNTIME: LazyLock<Runtime> = LazyLock::new(|| {
    let mut builder = tokio::runtime::Builder::new_multi_thread();
    builder.enable_all().thread_name("smaltino-core");
    #[cfg(target_os = "android")]
    builder.on_thread_start(android::stay_with_the_vm);
    builder.build().expect("the tokio runtime starts")
});

/// A call of the core that is polled, and dropped, with [`RUNTIME`] as tokio's context:
/// what it starts runs there, and what it waits for is woken from there, whichever thread
/// of the app is asking. Every `async` function of this file wraps its body in one; a
/// test below sees to that. Without it the first thing in the core that needs tokio
/// panics, because the app's threads are not tokio's.
///
/// It also keeps the app out of the core's own wake-ups: see [`Later`].
struct InRuntime<F>(Option<Pin<Box<F>>>);

fn in_runtime<F: Future>(call: F) -> InRuntime<F> {
    InRuntime(Some(Box::pin(call)))
}

impl<F: Future> Future for InRuntime<F> {
    type Output = F::Output;

    fn poll(mut self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<F::Output> {
        let _runtime = RUNTIME.enter();
        let call = self.0.as_mut().expect("not asked again after its answer");
        let later = Waker::from(Arc::new(Later(context.waker().clone())));
        deep_enough(|| call.as_mut().poll(&mut Context::from_waker(&later)))
    }
}

/// Runs a call of the core with stack enough for it, on whichever thread of the app asks.
///
/// A call is polled on the app's own thread, and the SDK's futures nest deeply: building a
/// timeline takes more than half a megabyte of stack in an unoptimised core. Swift runs
/// its `async` code on threads of 512 KiB, and the first room opened in the simulator
/// overflowed one (2026-11-20). On iOS, where too little is left, the call goes on in a
/// stack of its own for as long as this poll lasts.
///
/// Not on Android (measured 2026-12-09): a release core takes at most about 190 KiB for the
/// deepest call the app makes off its main thread, of the 1038 KB a `Dispatchers.Default`
/// thread has; only an unoptimised core comes near it (`open_timeline` about 1 MiB, which
/// the app calls on its main thread, 8 MiB). And a stack switched here breaks every call into
/// Java made during the poll (a listener handed the first items, the platform's certificate
/// check): ART threw StackOverflowError on the first of them, from a stack it did not know.
/// Should a debug build need a deep call off the main thread, give that call a Java thread
/// with a bigger stack in Kotlin instead.
#[cfg(target_os = "ios")]
fn deep_enough<R>(call: impl FnOnce() -> R) -> R {
    /// Less than this left, and the call gets a stack of its own...
    const LEFT: usize = 4 * 1024 * 1024;
    /// ...this large, which is what a main thread has.
    const STACK: usize = 8 * 1024 * 1024;
    stacker::maybe_grow(LEFT, STACK, call)
}

#[cfg(not(target_os = "ios"))]
fn deep_enough<R>(call: impl FnOnce() -> R) -> R {
    call()
}

/// Tells the app that a call of its has news, from a task of its own and not from where
/// the news arose.
///
/// The waker `UniFFI` hands a call is the app's own code: waking it runs the app's
/// continuation there and then, and a continuation may ask for the answer on the spot,
/// on the same thread. But whoever wakes may hold a lock at that moment that the answer
/// needs: `futures_util`'s `Shared`, which the SDK uses for loading older messages, wakes
/// its waiters with their list locked, and adding to that list is how the answer is asked
/// for. Seen on Android: the thread waits for itself, and the room it was loading gets no
/// more updates. So the app is told a moment later, with nothing held.
struct Later(Waker);

impl Wake for Later {
    fn wake(self: Arc<Self>) {
        self.wake_by_ref();
    }

    fn wake_by_ref(self: &Arc<Self>) {
        let app = self.0.clone();
        RUNTIME.spawn(async move { app.wake() });
    }
}

impl<F> Drop for InRuntime<F> {
    fn drop(&mut self) {
        // A call given up half-way lets go of what it held: timers, connections.
        let _runtime = RUNTIME.enter();
        // Letting go goes as deep as the call went.
        deep_enough(|| drop(self.0.take()));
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
/// so beside it (in its own words).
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
}

impl From<smaltino_core::Error> for ClientError {
    fn from(error: smaltino_core::Error) -> Self {
        let message = error.message();
        match error {
            smaltino_core::Error::RoomAddressTaken(_) => return Self::AddressTaken(message),
            smaltino_core::Error::RoomAddressInvalid(_) => return Self::AddressInvalid(message),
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
    pub async fn enter_check_code(&self, typed: String) -> Result<(), ClientError> {
        in_runtime(async { Ok(self.0.enter_check_code(&typed).await?) }).await
    }

    /// The page to approve the new device at has been opened.
    pub async fn approval_opened(&self) -> Result<(), ClientError> {
        in_runtime(async { Ok(self.0.approval_opened().await?) }).await
    }

    /// Gives up, where the other device can still be told so.
    pub async fn cancel(&self) {
        in_runtime(async { self.0.cancel().await }).await;
    }

    /// Has the session of the new device this signs in renew its tokens as one that
    /// another process uses too, kept by `keeper`: see `Client.restore_shared`. Asked
    /// before `sign_in_showing` or `sign_in_scanned`.
    pub fn share_renewals(&self, keeper: Arc<dyn SessionKeeper>) {
        self.0.share_renewals(keeper);
    }

    /// As a new device that shows a code: signs in at `homeserver`.
    pub async fn sign_in_showing(
        &self,
        store_dir: String,
        store_key: Option<Vec<u8>>,
        homeserver: String,
        home: String,
        listener: Arc<dyn QrStepListener>,
    ) -> Result<Arc<Client>, ClientError> {
        in_runtime(async {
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
        &self,
        store_dir: String,
        store_key: Option<Vec<u8>>,
        code: Vec<u8>,
        home: String,
        listener: Arc<dyn QrStepListener>,
    ) -> Result<Arc<Client>, ClientError> {
        in_runtime(async {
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

/// What is typed as a new room's address, made into one as it is typed: see
/// `smaltino_core::room_address_part`.
// (UniFFI hands over what it owns.)
#[allow(clippy::needless_pass_by_value)]
#[uniffi::export]
pub fn room_address_part(typed: String) -> String {
    smaltino_core::room_address_part(&typed)
}

/// The first link in `text` that a preview could be of, as a preview names it: see
/// `smaltino_core::first_link`. What a box being written in keys its preview by.
#[allow(clippy::needless_pass_by_value)]
#[uniffi::export]
pub fn first_link(text: String) -> Option<String> {
    smaltino_core::first_link(&text)
}

/// The address proposed for a new public room of this name, the part before the colon:
/// see `smaltino_core::room_address_proposal`.
#[allow(clippy::needless_pass_by_value)]
#[uniffi::export]
pub fn room_address_proposal(name: String) -> String {
    smaltino_core::room_address_proposal(&name)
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

#[uniffi::export]
pub async fn sign_in_ways(homeserver: String) -> Result<SignInWays, ClientError> {
    in_runtime(async { Ok(smaltino_core::sign_in_ways(&homeserver).await?) }).await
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
    in_runtime(async {
        let store = StoreConfig {
            base: store_dir,
            key: store_key,
        };
        let begun = App::begin_oauth(&store, &homeserver, &comes_back_to, &home, true).await?;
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
    in_runtime(async {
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
    in_runtime(async {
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
    in_runtime(async {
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
    pub async fn finish(&self, came_back_with: String) -> Result<Arc<Client>, ClientError> {
        in_runtime(async {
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

/// Receives a room's details now and whenever they change.
#[uniffi::export(with_foreign)]
pub trait RoomDetailsListener: Send + Sync {
    fn on_update(&self, details: RoomDetails);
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

    pub fn set_filter(&self, filter: RoomListFilter, room_ids: Option<Vec<String>>) {
        if let Some(list) = &*self.0.lock().unwrap_or_else(PoisonError::into_inner) {
            list.set_filter(filter, room_ids);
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
        in_runtime(async {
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
        in_runtime(async {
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
        in_runtime(async {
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
        in_runtime(async {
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

    pub fn device_id(&self) -> String {
        self.app.device_id().to_owned()
    }

    pub async fn start_sync(&self) {
        in_runtime(async {
            self.app.start_sync().await;
        })
        .await;
    }

    pub async fn stop_sync(&self) {
        in_runtime(async {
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
    pub async fn pause(&self) -> Result<(), ClientError> {
        in_runtime(async { Ok(self.app.pause().await?) }).await
    }

    /// Takes the databases up again after `pause`, sends what was waiting, and syncs
    /// again if the app did: what arrived meanwhile comes in. Calls off a pause that is
    /// still under way. Does nothing when the app is not paused.
    pub async fn resume(&self) -> Result<(), ClientError> {
        in_runtime(async { Ok(self.app.resume().await?) }).await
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
    pub async fn upgrade_room(&self, room_id: String) -> Result<String, ClientError> {
        in_runtime(async { Ok(self.app.upgrade_room(&room_id).await?) }).await
    }

    /// Goes where a room was moved to by an upgrade, joining it if need be; returns its ID.
    pub async fn follow_upgrade(&self, room_id: String) -> Result<String, ClientError> {
        in_runtime(async { Ok(self.app.follow_upgrade(&room_id).await?) }).await
    }

    /// As the device signed in, showing a code for a new device to scan: lets it in.
    pub async fn grant_showing(
        &self,
        login: Arc<QrLogin>,
        listener: Arc<dyn QrStepListener>,
    ) -> Result<(), ClientError> {
        in_runtime(async {
            let told: smaltino_core::Callback<QrStep> =
                Box::new(move |step| listener.on_step(step));
            Ok(self.app.grant_showing(&login.0, told).await?)
        })
        .await
    }

    /// As the device signed in, having scanned the code a new device shows: lets it in.
    pub async fn grant_scanned(
        &self,
        login: Arc<QrLogin>,
        code: Vec<u8>,
        listener: Arc<dyn QrStepListener>,
    ) -> Result<(), ClientError> {
        in_runtime(async {
            let told: smaltino_core::Callback<QrStep> =
                Box::new(move |step| listener.on_step(step));
            Ok(self.app.grant_scanned(&login.0, &code, told).await?)
        })
        .await
    }

    /// Asks to join the room at `address`, with why if `reason` says; returns its ID.
    pub async fn knock(
        &self,
        address: String,
        reason: Option<String>,
    ) -> Result<String, ClientError> {
        in_runtime(async { Ok(self.app.knock(&address, reason).await?) }).await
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
    pub async fn picture_rules(&self) -> Result<smaltino_core::PictureRules, ClientError> {
        in_runtime(async { Ok(self.app.picture_rules().await?) }).await
    }

    /// When pictures and videos in conversations show by themselves, for every device.
    pub async fn set_media_shown(
        &self,
        media: smaltino_core::ShowMedia,
    ) -> Result<smaltino_core::PictureRules, ClientError> {
        in_runtime(async { Ok(self.app.set_media_shown(media).await?) }).await
    }

    /// Whether invitations show the pictures of the room and of who invited.
    pub async fn set_invite_pictures(
        &self,
        shown: bool,
    ) -> Result<smaltino_core::PictureRules, ClientError> {
        in_runtime(async { Ok(self.app.set_invite_pictures(shown).await?) }).await
    }

    /// Tells `listener` how the user wants pictures, now and on every change.
    pub async fn subscribe_picture_rules(
        &self,
        listener: Arc<dyn PictureRulesListener>,
    ) -> Result<Arc<Subscription>, ClientError> {
        in_runtime(async {
            Ok(Subscription::new(
                self.app
                    .subscribe_picture_rules(Box::new(move |rules| listener.on_update(rules)))
                    .await?,
            ))
        })
        .await
    }

    /// The theme chosen for the account, as this device knows it.
    pub async fn theme_choice(&self) -> smaltino_core::ThemeChoice {
        in_runtime(async { self.app.theme_choice().await }).await
    }

    /// Chooses the theme for every device of the account.
    pub async fn set_theme_choice(
        &self,
        choice: smaltino_core::ThemeChoice,
    ) -> Result<(), ClientError> {
        in_runtime(async { Ok(self.app.set_theme_choice(choice).await?) }).await
    }

    /// Tells `listener` the theme chosen for the account, now and on every change.
    pub async fn subscribe_theme_choice(
        &self,
        listener: Arc<dyn ThemeChoiceListener>,
    ) -> Result<Arc<Subscription>, ClientError> {
        in_runtime(async {
            Ok(Subscription::new(
                self.app
                    .subscribe_theme_choice(Box::new(move |choice| listener.on_change(choice)))
                    .await?,
            ))
        })
        .await
    }

    /// The ID of a room's first event at or after `timestamp` (milliseconds; 0 for its very
    /// start), or none where nothing was said since: for going to a date.
    pub async fn event_at(
        &self,
        room_id: String,
        timestamp: u64,
    ) -> Result<Option<String>, ClientError> {
        in_runtime(async { Ok(self.app.event_at(&room_id, timestamp).await?) }).await
    }

    /// Sends words, a file, or a file with words under it to each of several rooms, side by
    /// side: `listener` is told how it went in each, as each one's outcome comes; all of them
    /// at the end, in the order of `room_ids` (`App::send_to_rooms`).
    pub async fn send_to_rooms(
        &self,
        room_ids: Vec<String>,
        what: smaltino_core::Outgoing,
        listener: Arc<dyn SentToListener>,
    ) -> Result<Vec<smaltino_core::SentTo>, ClientError> {
        in_runtime(async {
            let told: smaltino_core::Callback<smaltino_core::SentTo> =
                Box::new(move |sent| listener.on_sent(sent));
            Ok(self.app.send_to_rooms(&room_ids, &what, told).await)
        })
        .await
    }

    /// "Try again" for a room where sending to several went wrong: what waits there of it
    /// (`SentTo.waiting`) is sent once more, in its place (`App::send_again`).
    pub async fn send_again(
        &self,
        room_id: String,
        waiting: Vec<String>,
    ) -> Result<smaltino_core::SentTo, ClientError> {
        in_runtime(async { Ok(self.app.send_again(&room_id, &waiting).await) }).await
    }

    /// A room's conversation from its start, oldest first, to export; `listener` is told
    /// how many events have been gathered, as they come.
    pub async fn export_room(
        &self,
        room_id: String,
        period: smaltino_core::ExportPeriod,
        listener: Arc<dyn ExportListener>,
    ) -> Result<Vec<smaltino_core::ExportedEvent>, ClientError> {
        in_runtime(async {
            let told: smaltino_core::Callback<smaltino_core::ExportProgress> =
                Box::new(move |progress| listener.on_progress(progress));
            Ok(self.app.export_room(&room_id, period, told).await?)
        })
        .await
    }

    /// A room's conversation over `period` as JSON, to export.
    pub async fn export_room_json(
        &self,
        room_id: String,
        period: smaltino_core::ExportPeriod,
        listener: Arc<dyn ExportListener>,
    ) -> Result<String, ClientError> {
        in_runtime(async {
            let told: smaltino_core::Callback<smaltino_core::ExportProgress> =
                Box::new(move |progress| listener.on_progress(progress));
            Ok(self.app.export_room_json(&room_id, period, told).await?)
        })
        .await
    }

    /// Starts sharing the user's place in a room for `minutes` (live location); the places
    /// follow by `share_location_now`.
    pub async fn start_sharing_location(
        &self,
        room_id: String,
        minutes: u32,
    ) -> Result<(), ClientError> {
        in_runtime(async { Ok(self.app.start_sharing_location(&room_id, minutes).await?) }).await
    }

    /// Tells a room where the user is now, in a share going on there.
    pub async fn share_location_now(
        &self,
        room_id: String,
        latitude: f64,
        longitude: f64,
        uncertainty: Option<f64>,
    ) -> Result<(), ClientError> {
        in_runtime(async {
            Ok(self
                .app
                .share_location_now(&room_id, latitude, longitude, uncertainty)
                .await?)
        })
        .await
    }

    /// Stops sharing the user's place in a room.
    pub async fn stop_sharing_location(&self, room_id: String) -> Result<(), ClientError> {
        in_runtime(async { Ok(self.app.stop_sharing_location(&room_id).await?) }).await
    }

    /// The rooms the user shares their place in now, and until when.
    pub async fn sharing_location(&self) -> Result<Vec<smaltino_core::LocationShare>, ClientError> {
        in_runtime(async { Ok(self.app.sharing_location().await?) }).await
    }

    /// Lets someone who asked into a room, or refuses them, with why if `reason` says.
    pub async fn answer_join_request(
        &self,
        room_id: String,
        user_id: String,
        let_in: bool,
        reason: Option<String>,
    ) -> Result<(), ClientError> {
        in_runtime(async {
            Ok(self
                .app
                .answer_join_request(&room_id, &user_id, let_in, reason)
                .await?)
        })
        .await
    }

    /// Someone's status (the user's own too), or null.
    pub async fn status_of(&self, user_id: String) -> Result<Option<Status>, ClientError> {
        in_runtime(async { Ok(self.app.status_of(&user_id).await?) }).await
    }

    /// Sets the user's own status, or with null takes it away.
    pub async fn set_status(&self, status: Option<Status>) -> Result<(), ClientError> {
        in_runtime(async { Ok(self.app.set_status(status).await?) }).await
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
        filter: RoomListFilter,
        room_ids: Option<Vec<String>>,
        query: String,
        listener: Arc<dyn RoomListListener>,
    ) -> Arc<RoomListSubscription> {
        let _runtime = RUNTIME.enter();
        let handle = self.app.subscribe_filtered_rooms(
            filter,
            room_ids,
            &query,
            Box::new(move |list| listener.on_update(list)),
        );
        Arc::new(RoomListSubscription(Mutex::new(Some(handle))))
    }

    /// Opens a room. The timeline stays live for as long as the returned object is kept.
    pub async fn open_timeline(
        &self,
        room_id: String,
        listener: Arc<dyn TimelineListener>,
    ) -> Result<Arc<Timeline>, ClientError> {
        in_runtime(async {
            let on_update = Box::new(move |items| listener.on_update(items));
            let handle = self.app.open_timeline(&room_id, on_update).await?;
            Ok(Arc::new(Timeline { handle }))
        })
        .await
    }

    /// Opens a room for the conversation on screen: as `open_timeline`, telling what
    /// changed rather than the whole list (`TimelineChangeListener`).
    pub async fn open_timeline_changes(
        &self,
        room_id: String,
        listener: Arc<dyn TimelineChangeListener>,
    ) -> Result<Arc<Timeline>, ClientError> {
        in_runtime(async {
            let on_changes = Box::new(move |changes| listener.on_changes(changes));
            let handle = self.app.open_timeline_changes(&room_id, on_changes).await?;
            Ok(Arc::new(Timeline { handle }))
        })
        .await
    }

    /// Joins the call of a room, or starts it: see `App::join_call`. The call lasts for as
    /// long as the returned object is kept, or until it is left.
    pub async fn join_call(
        &self,
        room_id: String,
        listener: Arc<dyn CallListener>,
    ) -> Result<Arc<Call>, ClientError> {
        in_runtime(async {
            let on_update = Box::new(move |update| listener.on_update(update));
            let handle = self.app.join_call(&room_id, on_update).await?;
            Ok(Arc::new(Call {
                handle: Mutex::new(Some(Arc::new(handle))),
            }))
        })
        .await
    }

    /// Opens a room at one of its events: see `App::open_timeline_at`.
    pub async fn open_timeline_at(
        &self,
        room_id: String,
        event_id: String,
        listener: Arc<dyn TimelineListener>,
    ) -> Result<Arc<Timeline>, ClientError> {
        in_runtime(async {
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
        &self,
        room_id: String,
        event_id: String,
        listener: Arc<dyn TimelineChangeListener>,
    ) -> Result<Arc<Timeline>, ClientError> {
        in_runtime(async {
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
        &self,
        room_id: String,
        event_id: String,
    ) -> Result<Option<String>, ClientError> {
        in_runtime(async { Ok(self.app.thread_of(&room_id, &event_id).await?) }).await
    }

    /// Opens the thread under a message of a room: see `App::open_thread`.
    pub async fn open_thread(
        &self,
        room_id: String,
        root_event_id: String,
        listener: Arc<dyn TimelineListener>,
    ) -> Result<Arc<Timeline>, ClientError> {
        in_runtime(async {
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
        &self,
        room_id: String,
        root_event_id: String,
        listener: Arc<dyn TimelineChangeListener>,
    ) -> Result<Arc<Timeline>, ClientError> {
        in_runtime(async {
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
    pub async fn join_room(&self, room_id: String) -> Result<(), ClientError> {
        in_runtime(async { Ok(self.app.join_room(&room_id).await?) }).await
    }

    /// Leaves a room, or declines an invitation to it.
    pub async fn leave_room(&self, room_id: String) -> Result<(), ClientError> {
        in_runtime(async { Ok(self.app.leave_room(&room_id).await?) }).await
    }

    pub async fn invite(&self, room_id: String, user_id: String) -> Result<(), ClientError> {
        in_runtime(async { Ok(self.app.invite(&room_id, &user_id).await?) }).await
    }

    /// A `matrix.to` link to a room, to give to others.
    pub async fn room_link(&self, room_id: String) -> Result<String, ClientError> {
        in_runtime(async { Ok(self.app.room_link(&room_id).await?) }).await
    }

    /// The files sent into a room, latest first: some of them, and `more` to hand back
    /// for older ones.
    pub async fn room_files(
        &self,
        room_id: String,
        more: Option<String>,
    ) -> Result<RoomFiles, ClientError> {
        in_runtime(async { Ok(self.app.room_files(&room_id, more.as_deref()).await?) }).await
    }

    /// The polls asked in a room, latest first: some of them, and `more` to hand back for
    /// older ones.
    pub async fn room_polls(
        &self,
        room_id: String,
        more: Option<String>,
    ) -> Result<RoomPolls, ClientError> {
        in_runtime(async { Ok(self.app.room_polls(&room_id, more.as_deref()).await?) }).await
    }

    /// Creates a room, invites the given people, and returns its ID. Inside the space
    /// given, if one is: its members may join it. A `public_room` anyone may join, and the
    /// server lists; by the `address` given, if one is, the part before the colon (an address
    /// that cannot be had throws `AddressTaken` or `AddressInvalid`). See
    /// `App::create_room_with`.
    #[uniffi::method(default(public_room = false, address = None))]
    pub async fn create_room(
        &self,
        name: Option<String>,
        invite: Vec<String>,
        encrypted: bool,
        space: Option<String>,
        public_room: bool,
        address: Option<String>,
    ) -> Result<String, ClientError> {
        in_runtime(async {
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
        &self,
        name: String,
        invite: Vec<String>,
    ) -> Result<String, ClientError> {
        in_runtime(async { Ok(self.app.create_space(&name, &invite).await?) }).await
    }

    /// The spaces the user is in and may put rooms in, by their IDs.
    pub async fn spaces_to_add_to(&self) -> Vec<String> {
        in_runtime(async { self.app.spaces_to_add_to().await }).await
    }

    /// The ID of the direct chat with this person; created, and the person invited, if
    /// there is none yet.
    pub async fn start_direct_chat(&self, user_id: String) -> Result<String, ClientError> {
        in_runtime(async { Ok(self.app.start_direct_chat(&user_id).await?) }).await
    }

    /// Looks someone up by full Matrix ID; `None` if there is no such user.
    pub async fn find_person(&self, user_id: String) -> Result<Option<Person>, ClientError> {
        in_runtime(async { Ok(self.app.find_person(&user_id).await?) }).await
    }

    /// Parental control as it stands on this device.
    pub fn parental(&self) -> Parental {
        self.app.parental()
    }

    /// Sets parental control's code, five digits.
    pub async fn set_parental_code(&self, code: String) -> Result<Parental, ClientError> {
        in_runtime(async { Ok(self.app.set_parental_code(&code).await?) }).await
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
        &self,
        enabled: bool,
        rooms: Vec<String>,
        people: Vec<String>,
    ) -> Result<Parental, ClientError> {
        in_runtime(async { Ok(self.app.set_parental(enabled, rooms, people).await?) }).await
    }

    /// The people of the rooms the user is in, for parental control to allow.
    pub async fn people_of_rooms(&self) -> Result<Vec<Person>, ClientError> {
        in_runtime(async { Ok(self.app.people_of_rooms().await?) }).await
    }

    /// Searches the homeserver's user directory.
    pub async fn search_people(
        &self,
        query: String,
        limit: u32,
    ) -> Result<Vec<Person>, ClientError> {
        in_runtime(async { Ok(self.app.search_people(&query, limit).await?) }).await
    }

    /// Finds the messages of a room that say `text` and pass `filter`. An unencrypted room
    /// is searched by the homeserver, any other by this device among the messages it
    /// holds. `more` is what an earlier answer gave for the rest of its results.
    pub async fn search_room(
        &self,
        room_id: String,
        text: String,
        filter: SearchFilter,
        more: Option<String>,
    ) -> Result<SearchResults, ClientError> {
        in_runtime(async {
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
        &self,
        room_id: Option<String>,
    ) -> Result<SearchAbilities, ClientError> {
        in_runtime(async { Ok(self.app.search_abilities(room_id.as_deref()).await?) }).await
    }

    /// Loads older messages from the homeserver, so that a search on this device reaches
    /// further back: of the room `room_id`, or with none of every encrypted room.
    pub async fn search_further_back(&self, room_id: Option<String>) -> Result<(), ClientError> {
        in_runtime(async { Ok(self.app.search_further_back(room_id.as_deref()).await?) }).await
    }

    /// The preview of the first link in `text`, a message of the room `room_id`, if there
    /// is one to show. The homeserver fetches the page; about a link from an encrypted
    /// room it is asked only with `sealed_too`. The preview's `image` is for `avatar`.
    /// `html` is the message's formatting, where it has any (the `html` of its body): the
    /// preview is then of the first link that shows.
    pub async fn link_preview(
        &self,
        room_id: String,
        text: String,
        html: Option<String>,
        sealed_too: bool,
    ) -> Result<Option<LinkPreview>, ClientError> {
        in_runtime(async {
            Ok(self
                .app
                .link_preview(&room_id, &text, html.as_deref(), sealed_too)
                .await?)
        })
        .await
    }

    /// As `link_preview`, but the homeserver is asked anew, whatever it answered before:
    /// for the user who tries again where it gave none.
    pub async fn link_preview_again(
        &self,
        room_id: String,
        text: String,
        html: Option<String>,
        sealed_too: bool,
    ) -> Result<Option<LinkPreview>, ClientError> {
        in_runtime(async {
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
        &self,
        text: String,
        filter: SearchFilter,
        more: Option<String>,
    ) -> Result<SearchResults, ClientError> {
        in_runtime(async { Ok(self.app.search_all(&text, &filter, more.as_deref()).await?) }).await
    }

    /// The bytes of an attachment; `source` comes from a media item of a timeline. With
    /// `fresh`, as the web's `media` has it, they are fetched anew and replace the kept copy
    /// once they have come: for a picture that could not be shown and is tried again.
    #[uniffi::method(default(fresh = false))]
    pub async fn media(&self, source: String, fresh: bool) -> Result<Vec<u8>, ClientError> {
        in_runtime(async { Ok(self.app.media_with_refresh(&source, fresh).await?) }).await
    }

    /// The bytes of a small square version of an `mxc://` picture, such as an avatar.
    pub async fn avatar(&self, mxc_uri: String, size: u32) -> Result<Vec<u8>, ClientError> {
        in_runtime(async { Ok(self.app.avatar(&mxc_uri, size).await?) }).await
    }

    /// The user's own name and picture.
    pub async fn profile(&self) -> Result<Person, ClientError> {
        in_runtime(async { Ok(self.app.profile().await?) }).await
    }

    pub async fn set_display_name(&self, name: String) -> Result<(), ClientError> {
        in_runtime(async { Ok(self.app.set_display_name(&name).await?) }).await
    }

    /// Uploads a picture as the user's avatar and returns its `mxc://` URI.
    pub async fn set_avatar(&self, mime: String, bytes: Vec<u8>) -> Result<String, ClientError> {
        in_runtime(async { Ok(self.app.set_avatar(&mime, bytes).await?) }).await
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
    pub async fn rings_looked_at(&self) -> Vec<Ring> {
        in_runtime(async { self.app.rings_looked_at().await }).await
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
    pub async fn decline_ring(&self, room_id: String) -> Result<(), ClientError> {
        in_runtime(async { Ok(self.app.decline_ring(&room_id).await?) }).await
    }

    /// Declines the ring that the event `event_id` in `room_id` is, as its notification
    /// knows it, whether this device has heard it itself or not: it does not ring here
    /// afterwards, and the one who called is told.
    pub async fn decline_ring_event(
        &self,
        room_id: String,
        event_id: String,
    ) -> Result<(), ClientError> {
        in_runtime(async { Ok(self.app.decline_ring_event(&room_id, &event_id).await?) }).await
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

    /// Tells the room that the user is typing, or has stopped.
    pub async fn set_typing(&self, room_id: String, typing: bool) -> Result<(), ClientError> {
        in_runtime(async { Ok(self.app.set_typing(&room_id, typing).await?) }).await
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
    pub async fn accept_identity(&self, user_id: String) -> Result<(), ClientError> {
        in_runtime(async { Ok(self.app.accept_identity(&user_id).await?) }).await
    }

    /// Withdraws the verification of someone whose identity changed after it.
    pub async fn withdraw_verification(&self, user_id: String) -> Result<(), ClientError> {
        in_runtime(async { Ok(self.app.withdraw_verification(&user_id).await?) }).await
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
    pub async fn set_room_name(&self, room_id: String, name: String) -> Result<(), ClientError> {
        in_runtime(async { Ok(self.app.set_room_name(&room_id, &name).await?) }).await
    }

    /// Gives a room a picture.
    pub async fn set_room_picture(
        &self,
        room_id: String,
        mime: String,
        bytes: Vec<u8>,
    ) -> Result<(), ClientError> {
        in_runtime(async { Ok(self.app.set_room_picture(&room_id, &mime, bytes).await?) }).await
    }

    /// Says what a room is about; an empty topic clears it.
    pub async fn set_room_topic(&self, room_id: String, topic: String) -> Result<(), ClientError> {
        in_runtime(async { Ok(self.app.set_room_topic(&room_id, &topic).await?) }).await
    }

    /// Takes someone out of a room, or takes back their invitation to it.
    pub async fn remove_member(&self, room_id: String, user_id: String) -> Result<(), ClientError> {
        in_runtime(async { Ok(self.app.remove_member(&room_id, &user_id).await?) }).await
    }

    /// Bans someone from a room.
    pub async fn ban_member(
        &self,
        room_id: String,
        user_id: String,
        reason: Option<String>,
    ) -> Result<(), ClientError> {
        in_runtime(async {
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
        &self,
        room_id: String,
        text: String,
    ) -> Result<Commanded, ClientError> {
        in_runtime(async { Ok(self.app.run_command(&room_id, &text).await?) }).await
    }

    /// How the user keeps a room: favourite, marked unread, how much they hear of it (`None`
    /// while this device does not know yet: ask again when `subscribe_hearing` tells of the
    /// account's rules).
    pub async fn tending(&self, room_id: String) -> Result<Tending, ClientError> {
        in_runtime(async { Ok(self.app.tending(&room_id).await?) }).await
    }

    /// How a room is run, and what of that the user may change.
    pub async fn room_settings(&self, room_id: String) -> Result<RoomSettings, ClientError> {
        in_runtime(async { Ok(self.app.room_settings(&room_id).await?) }).await
    }

    /// For developer mode: a room's version, creator, state and account data, as JSON.
    pub async fn room_sources(&self, room_id: String) -> Result<RoomSources, ClientError> {
        in_runtime(async { Ok(self.app.room_sources(&room_id).await?) }).await
    }

    /// Says who may come into a room.
    pub async fn set_joining(&self, room_id: String, joining: Joining) -> Result<(), ClientError> {
        in_runtime(async { Ok(self.app.set_joining(&room_id, joining).await?) }).await
    }

    /// Says who may read what was said in a room before.
    pub async fn set_history(&self, room_id: String, history: History) -> Result<(), ClientError> {
        in_runtime(async { Ok(self.app.set_history(&room_id, history).await?) }).await
    }

    /// Gives a room an address, or takes its address away with none.
    pub async fn set_address(
        &self,
        room_id: String,
        address: Option<String>,
    ) -> Result<(), ClientError> {
        in_runtime(async { Ok(self.app.set_address(&room_id, address.as_deref()).await?) }).await
    }

    /// Has the homeserver list a room for anyone to find, or not.
    pub async fn set_listed(&self, room_id: String, listed: bool) -> Result<(), ClientError> {
        in_runtime(async { Ok(self.app.set_listed(&room_id, listed).await?) }).await
    }

    /// Switches encryption on in a room, for good.
    pub async fn encrypt_room(&self, room_id: String) -> Result<(), ClientError> {
        in_runtime(async { Ok(self.app.encrypt_room(&room_id).await?) }).await
    }

    /// Says which role it takes to do each thing in a room.
    pub async fn set_levels(&self, room_id: String, levels: Levels) -> Result<(), ClientError> {
        in_runtime(async { Ok(self.app.set_levels(&room_id, levels).await?) }).await
    }

    /// Gives someone in a room a role.
    pub async fn set_role(
        &self,
        room_id: String,
        user_id: String,
        role: Role,
    ) -> Result<(), ClientError> {
        in_runtime(async { Ok(self.app.set_role(&room_id, &user_id, role).await?) }).await
    }

    /// What a room keeps pinned, and whether the user may change that.
    pub async fn pins(&self, room_id: String) -> Result<Pins, ClientError> {
        in_runtime(async { Ok(self.app.pins(&room_id).await?) }).await
    }

    /// Pins a message of a room, or takes it off the pinned ones.
    pub async fn set_pinned(
        &self,
        room_id: String,
        event_id: String,
        pinned: bool,
    ) -> Result<(), ClientError> {
        in_runtime(async { Ok(self.app.set_pinned(&room_id, &event_id, pinned).await?) }).await
    }

    /// Has the homeserver wake this device through a push gateway; `account`, a tag of the
    /// app's own for this account, comes back with every push through it (never the Matrix
    /// ID: the gateway sees it). None where the app has no need of it.
    #[uniffi::method(default(account = None))]
    pub async fn set_pusher(
        &self,
        gateway: String,
        app_id: String,
        pushkey: String,
        device_name: String,
        language: String,
        account: Option<String>,
    ) -> Result<(), ClientError> {
        in_runtime(async {
            Ok(self
                .app
                .set_pusher(
                    &gateway,
                    &app_id,
                    &pushkey,
                    &device_name,
                    &language,
                    account.as_deref(),
                )
                .await?)
        })
        .await
    }

    /// Whether the homeserver lists this device's pusher, and so would wake it.
    pub async fn has_pusher(&self, app_id: String, pushkey: String) -> Result<bool, ClientError> {
        in_runtime(async { Ok(self.app.has_pusher(&app_id, &pushkey).await?) }).await
    }

    /// Stops the homeserver waking this device through that key.
    pub async fn remove_pusher(&self, app_id: String, pushkey: String) -> Result<(), ClientError> {
        in_runtime(async { Ok(self.app.remove_pusher(&app_id, &pushkey).await?) }).await
    }

    /// Whether the user may delete what others wrote in a room.
    pub async fn may_delete_others(&self, room_id: String) -> Result<bool, ClientError> {
        in_runtime(async { Ok(self.app.may_delete_others(&room_id).await?) }).await
    }

    /// Puts a room among the favourites, or takes it out.
    pub async fn set_favourite(&self, room_id: String, favourite: bool) -> Result<(), ClientError> {
        in_runtime(async { Ok(self.app.set_favourite(&room_id, favourite).await?) }).await
    }

    /// The emoji picked, the most often picked first, kept with the account.
    pub async fn recent_emoji(&self) -> Result<Vec<String>, ClientError> {
        in_runtime(async { Ok(self.app.recent_emoji().await?) }).await
    }

    /// Tells the account that an emoji was picked: it counts once more, on every device.
    pub async fn emoji_picked(&self, emoji: String) -> Result<(), ClientError> {
        in_runtime(async { Ok(self.app.emoji_picked(&emoji).await?) }).await
    }

    /// The rooms the user has left or was banned from, as this device knows them; not
    /// those forgotten.
    pub async fn left_rooms(&self) -> Result<Vec<smaltino_core::LeftRoom>, ClientError> {
        in_runtime(async { Ok(self.app.left_rooms().await?) }).await
    }

    /// Forgets a room the user is no longer in.
    pub async fn forget_room(&self, room_id: String) -> Result<(), ClientError> {
        in_runtime(async { Ok(self.app.forget_room(&room_id).await?) }).await
    }

    /// Puts a room aside as of low priority, or takes it back.
    pub async fn set_low_priority(&self, room_id: String, low: bool) -> Result<(), ClientError> {
        in_runtime(async { Ok(self.app.set_low_priority(&room_id, low).await?) }).await
    }

    /// Marks a room as unread, or as read.
    pub async fn mark_room_unread(&self, room_id: String, unread: bool) -> Result<(), ClientError> {
        in_runtime(async { Ok(self.app.mark_room_unread(&room_id, unread).await?) }).await
    }

    /// Marks a room read through the message shown on a notification.
    pub async fn mark_notification_read(
        &self,
        room_id: String,
        event_id: String,
    ) -> Result<(), ClientError> {
        in_runtime(async { Ok(self.app.mark_notification_read(&room_id, &event_id).await?) }).await
    }

    /// What waits to be read in a room, oldest first, the newest `at_most`: see
    /// `App::unread_messages`.
    pub async fn unread_messages(
        &self,
        room_id: String,
        at_most: u32,
    ) -> Result<Vec<Announcement>, ClientError> {
        in_runtime(async { Ok(self.app.unread_messages(&room_id, at_most).await?) }).await
    }

    /// Sends words to a room without its conversation open, and marks it read.
    pub async fn answer(&self, room_id: String, text: String) -> Result<(), ClientError> {
        in_runtime(async { Ok(self.app.answer(&room_id, &text).await?) }).await
    }

    /// Chooses how much of a room the user is told about; done once this device has the
    /// choice back from the server, and fails if it has not come back in time.
    pub async fn set_notifying(&self, room_id: String, how: Notifying) -> Result<(), ClientError> {
        in_runtime(async { Ok(self.app.set_notifying(&room_id, how).await?) }).await
    }

    /// Hears of a muted room again, as the user's general settings have it (or every
    /// message); returns how much is heard of it now. See `App::unmute_room`.
    pub async fn unmute_room(&self, room_id: String) -> Result<Notifying, ClientError> {
        in_runtime(async { Ok(self.app.unmute_room(&room_id).await?) }).await
    }

    /// Slaps someone in a room around a bit with a large trout: see `App::slap`.
    pub async fn slap(&self, room_id: String, user_id: String) -> Result<(), ClientError> {
        in_runtime(async { Ok(self.app.slap(&room_id, &user_id).await?) }).await
    }

    /// Where the account is managed, for one that signs in at its server's own page.
    pub async fn account_page(&self) -> Option<String> {
        in_runtime(async { self.app.account_page().await }).await
    }

    /// The account's email addresses, and whether the server lets them be changed here.
    pub async fn email_addresses(&self) -> Result<smaltino_core::EmailAddresses, ClientError> {
        in_runtime(async { Ok(self.app.email_addresses().await?) }).await
    }

    /// Has the server mail a code to `address`, to add it to the account; again for the same
    /// address, it mails again.
    pub async fn send_email_code(&self, address: String) -> Result<(), ClientError> {
        in_runtime(async { Ok(self.app.send_email_code(&address).await?) }).await
    }

    /// Puts `address` on the account, after its mail: with the `code` from it, or, without
    /// one, once its link was opened; and the user's `password`.
    pub async fn add_email(
        &self,
        address: String,
        code: Option<String>,
        password: String,
    ) -> Result<(), ClientError> {
        in_runtime(async { Ok(self.app.add_email(&address, code, &password).await?) }).await
    }

    /// Takes `address` off the account.
    pub async fn remove_email(&self, address: String) -> Result<(), ClientError> {
        in_runtime(async { Ok(self.app.remove_email(&address).await?) }).await
    }

    /// Gives the account a new password, after the one it has now.
    pub async fn change_password(&self, old: String, new: String) -> Result<(), ClientError> {
        in_runtime(async { Ok(self.app.change_password(&old, &new).await?) }).await
    }

    /// Deletes the account for good, after its password; `erase` asks the server to forget
    /// what it sent too.
    pub async fn delete_account(&self, password: String, erase: bool) -> Result<(), ClientError> {
        in_runtime(async { Ok(self.app.delete_account(&password, erase).await?) }).await
    }

    /// Reports someone to those who run the homeserver, with why. False where the server does
    /// not take reports of people (before Matrix 1.14): the app says so.
    pub async fn report_person(
        &self,
        user_id: String,
        reason: String,
    ) -> Result<bool, ClientError> {
        in_runtime(async { Ok(self.app.report_person(&user_id, &reason).await?) }).await
    }

    /// Whether the user has agreed to the community rules on this account (`App::rules_agreed`).
    pub async fn rules_agreed(&self) -> bool {
        in_runtime(async { self.app.rules_agreed().await }).await
    }

    /// Agrees to the community rules, on this device and with the account.
    pub async fn agree_to_rules(&self) -> Result<(), ClientError> {
        in_runtime(async { Ok(self.app.agree_to_rules().await?) }).await
    }

    /// Reports a whole room to those who run the homeserver, with why.
    pub async fn report_room(&self, room_id: String, reason: String) -> Result<(), ClientError> {
        in_runtime(async { Ok(self.app.report_room(&room_id, &reason).await?) }).await
    }

    /// Declines an invitation and ignores who sent it.
    pub async fn decline_and_ignore(&self, room_id: String) -> Result<(), ClientError> {
        in_runtime(async { Ok(self.app.decline_and_ignore(&room_id).await?) }).await
    }

    /// Ignores someone in every room, or stops ignoring them.
    pub async fn set_ignored(&self, user_id: String, ignored: bool) -> Result<(), ClientError> {
        in_runtime(async { Ok(self.app.set_ignored(&user_id, ignored).await?) }).await
    }

    /// The people the user ignores, by name; to be asked again after `set_ignored`.
    pub async fn ignored_people(&self) -> Result<Vec<Person>, ClientError> {
        in_runtime(async { Ok(self.app.ignored_people().await?) }).await
    }

    /// Where a link leads, if it is a link to a person, a room or a message in Matrix.
    pub async fn link_target(&self, link: String) -> Result<Option<LinkTarget>, ClientError> {
        in_runtime(async { Ok(self.app.link_target(&link).await?) }).await
    }

    /// Moving pictures at Giphy for what is sought, or the ones much used right now.
    pub async fn gif_search(&self, key: String, sought: String) -> Result<Vec<Gif>, ClientError> {
        in_runtime(async { Ok(self.app.gif_search(&key, &sought).await?) }).await
    }

    /// The bytes of a picture at Giphy.
    pub async fn gif_bytes(&self, url: String) -> Result<Vec<u8>, ClientError> {
        in_runtime(async { Ok(self.app.gif_bytes(&url).await?) }).await
    }

    /// The packs of pictures that can be sent as stickers in a room.
    pub async fn image_packs(&self, room_id: String) -> Result<Vec<ImagePack>, ClientError> {
        in_runtime(async { Ok(self.app.image_packs(&room_id).await?) }).await
    }

    /// What the user tells others: read receipts for everyone, and being seen online.
    pub async fn privacy(&self) -> Privacy {
        in_runtime(async { self.app.privacy().await }).await
    }

    /// Changes what the user tells others, on every smaltino device of the account.
    pub async fn set_privacy(&self, privacy: Privacy) -> Result<(), ClientError> {
        in_runtime(async { Ok(self.app.set_privacy(privacy).await?) }).await
    }

    /// How present someone is; null where their server will not say.
    pub async fn presence_of(&self, user_id: String) -> Result<Option<Presence>, ClientError> {
        in_runtime(async { Ok(self.app.presence_of(&user_id).await?) }).await
    }

    /// The threads of a room, those with the latest answers first.
    pub async fn room_threads(&self, room_id: String) -> Result<Vec<RoomThread>, ClientError> {
        in_runtime(async { Ok(self.app.room_threads(&room_id).await?) }).await
    }

    /// The packs of emoji of one's own (custom emoji) that can be written in a room, as
    /// `:name:`, or reacted with.
    pub async fn emoticon_packs(&self, room_id: String) -> Result<Vec<ImagePack>, ClientError> {
        in_runtime(async { Ok(self.app.emoticon_packs(&room_id).await?) }).await
    }

    pub async fn emoji_permissions(
        &self,
        room_id: String,
    ) -> Result<EmojiPermissions, ClientError> {
        in_runtime(async { Ok(self.app.emoji_permissions(&room_id).await?) }).await
    }

    pub async fn preview_emoji_zip(
        &self,
        room_id: String,
        bytes: Vec<u8>,
    ) -> Result<EmojiZipPreview, ClientError> {
        in_runtime(async { Ok(self.app.preview_emoji_zip(&room_id, &bytes).await?) }).await
    }

    pub async fn import_emoji_zip(
        &self,
        room_id: String,
        pack_name: String,
        bytes: Vec<u8>,
        names: Vec<String>,
    ) -> Result<u32, ClientError> {
        in_runtime(async {
            Ok(self
                .app
                .import_emoji_zip(&room_id, &pack_name, &bytes, &names)
                .await?)
        })
        .await
    }

    /// The packs a room holds itself, each with all its pictures (emoji and stickers
    /// alike), for its info. See `App::room_packs`.
    pub async fn room_packs(&self, room_id: String) -> Result<Vec<ImagePack>, ClientError> {
        in_runtime(async { Ok(self.app.room_packs(&room_id).await?) }).await
    }

    /// Uploads a picture into a pack of a room; resolves to the name it got there.
    #[allow(clippy::too_many_arguments)]
    pub async fn add_to_pack(
        &self,
        room_id: String,
        key: String,
        name: String,
        mime: String,
        bytes: Vec<u8>,
        width: Option<u32>,
        height: Option<u32>,
        usage: PackUse,
    ) -> Result<String, ClientError> {
        in_runtime(async {
            Ok(self
                .app
                .add_to_pack(&room_id, &key, &name, &mime, bytes, width, height, usage)
                .await?)
        })
        .await
    }

    /// Uploads a picture, for a pack: resolves to its `mxc://` address.
    pub async fn upload_for_pack(
        &self,
        mime: String,
        bytes: Vec<u8>,
    ) -> Result<String, ClientError> {
        in_runtime(async { Ok(self.app.upload_for_pack(&mime, bytes).await?) }).await
    }

    /// Puts uploaded pictures into the user's own pack, kept with the account.
    pub async fn put_in_own_pack(
        &self,
        images: Vec<PackImage>,
        attribution: Option<String>,
        usage: PackUse,
    ) -> Result<(), ClientError> {
        in_runtime(async {
            Ok(self
                .app
                .put_in_own_pack(images, attribution.as_deref(), usage)
                .await?)
        })
        .await
    }

    /// Takes a picture out of the user's own pack.
    pub async fn remove_from_own_pack(&self, name: String) -> Result<(), ClientError> {
        in_runtime(async { Ok(self.app.remove_from_own_pack(&name).await?) }).await
    }

    /// Takes a picture out of a pack of a room.
    pub async fn remove_from_pack(
        &self,
        room_id: String,
        key: String,
        name: String,
    ) -> Result<(), ClientError> {
        in_runtime(async { Ok(self.app.remove_from_pack(&room_id, &key, &name).await?) }).await
    }

    /// Has a pack of a room with the user in every room, or only in its own.
    pub async fn set_pack_everywhere(
        &self,
        room_id: String,
        key: String,
        on: bool,
    ) -> Result<(), ClientError> {
        in_runtime(async { Ok(self.app.set_pack_everywhere(&room_id, &key, on).await?) }).await
    }

    /// Whether the room directory shows rooms marked for adults, kept with the account.
    pub async fn adult_rooms_shown(&self) -> bool {
        in_runtime(async { self.app.adult_rooms_shown().await }).await
    }

    /// Shows rooms marked for adults in the directory, or leaves them out, on every device.
    pub async fn set_adult_rooms_shown(&self, shown: bool) -> Result<(), ClientError> {
        in_runtime(async { Ok(self.app.set_adult_rooms_shown(shown).await?) }).await
    }

    /// The rooms a homeserver lists as public: see `App::public_rooms`.
    pub async fn public_rooms(
        &self,
        sought: Option<String>,
        server: Option<String>,
    ) -> Result<Vec<PublicRoom>, ClientError> {
        in_runtime(async {
            Ok(self
                .app
                .public_rooms(sought.as_deref(), server.as_deref())
                .await?)
        })
        .await
    }

    /// The rooms of a space, joined or not: see `App::space_rooms`.
    pub async fn space_rooms(&self, space_id: String) -> Result<Vec<PublicRoom>, ClientError> {
        in_runtime(async { Ok(self.app.space_rooms(&space_id).await?) }).await
    }

    /// Joins a room by its address or ID, and returns its ID.
    pub async fn join(&self, address: String) -> Result<String, ClientError> {
        in_runtime(async { Ok(self.app.join(&address).await?) }).await
    }

    /// What can be told of a room before it is joined, by its address or ID.
    pub async fn room_preview(&self, address: String) -> Result<RoomPreview, ClientError> {
        in_runtime(async { Ok(self.app.room_preview(&address).await?) }).await
    }

    /// What the user hears of across the account.
    pub async fn hearing(&self) -> Result<Hearing, ClientError> {
        in_runtime(async { Ok(self.app.hearing().await?) }).await
    }

    /// Tells `listener` what the user hears of across the account, now and on every change.
    pub async fn subscribe_hearing(&self, listener: Arc<dyn HearingListener>) -> Arc<Subscription> {
        in_runtime(async {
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
        &self,
        one_to_one: bool,
        how: Notifying,
    ) -> Result<Hearing, ClientError> {
        in_runtime(async { Ok(self.app.set_default_hearing(one_to_one, how).await?) }).await
    }

    /// Whether messages to everyone in a room ("@room") are heard of.
    pub async fn set_room_mentions_heard(&self, on: bool) -> Result<Hearing, ClientError> {
        in_runtime(async { Ok(self.app.set_room_mentions_heard(on).await?) }).await
    }

    /// Whether invitations are heard of.
    pub async fn set_invitations_heard(&self, on: bool) -> Result<Hearing, ClientError> {
        in_runtime(async { Ok(self.app.set_invitations_heard(on).await?) }).await
    }

    /// Adds a word that is heard of wherever it is said.
    pub async fn add_keyword(&self, keyword: String) -> Result<Hearing, ClientError> {
        in_runtime(async { Ok(self.app.add_keyword(&keyword).await?) }).await
    }

    /// Takes a word out of those that are heard of.
    pub async fn remove_keyword(&self, keyword: String) -> Result<Hearing, ClientError> {
        in_runtime(async { Ok(self.app.remove_keyword(&keyword).await?) }).await
    }

    /// Lifts a ban.
    pub async fn unban_member(&self, room_id: String, user_id: String) -> Result<(), ClientError> {
        in_runtime(async { Ok(self.app.unban_member(&room_id, &user_id).await?) }).await
    }

    /// How someone stands to a room, in it or not.
    pub async fn standing(
        &self,
        room_id: String,
        user_id: String,
    ) -> Result<Standing, ClientError> {
        in_runtime(async { Ok(self.app.standing(&room_id, &user_id).await?) }).await
    }

    pub fn subscribe_security(&self, listener: Arc<dyn SecurityListener>) -> Arc<Subscription> {
        let _runtime = RUNTIME.enter();
        Subscription::new(
            self.app
                .subscribe_security(Box::new(move |security| listener.on_change(security))),
        )
    }

    /// Creates a recovery key and returns it, to be shown once for the user to keep.
    pub async fn new_recovery_key(&self) -> Result<String, ClientError> {
        in_runtime(async { Ok(self.app.new_recovery_key().await?) }).await
    }

    /// Verifies this device with the recovery key and unlocks the message history.
    pub async fn recover(&self, recovery_key: String) -> Result<(), ClientError> {
        in_runtime(async { Ok(self.app.recover(&recovery_key).await?) }).await
    }

    /// Says what signing this device out would cost, for the question asked before it.
    pub async fn sign_out_risk(&self) -> SignOutRisk {
        in_runtime(async { self.app.sign_out_risk().await }).await
    }

    /// Says whether this is the account's recovery key, without using it.
    pub async fn check_recovery_key(&self, recovery_key: String) -> Result<bool, ClientError> {
        in_runtime(async { Ok(self.app.check_recovery_key(&recovery_key).await?) }).await
    }

    /// Begins giving the account a new identity, when nothing is left to prove the old one
    /// with; says what it waits for, if anything.
    pub async fn reset_identity(&self) -> Result<IdentityReset, ClientError> {
        in_runtime(async { Ok(self.app.reset_identity().await?) }).await
    }

    /// Finishes a reset of the identity: with the password, or once approved at the server.
    pub async fn confirm_identity_reset(
        &self,
        password: Option<String>,
    ) -> Result<(), ClientError> {
        in_runtime(async { Ok(self.app.confirm_identity_reset(password).await?) }).await
    }

    /// Gives up a reset of the identity that waited.
    pub async fn cancel_identity_reset(&self) {
        in_runtime(async { self.app.cancel_identity_reset().await }).await;
    }

    pub fn subscribe_devices(&self, listener: Arc<dyn DevicesListener>) -> Arc<Subscription> {
        let _runtime = RUNTIME.enter();
        Subscription::new(
            self.app
                .subscribe_devices(Box::new(move |devices| listener.on_update(devices))),
        )
    }

    /// Offers to compare emoji with one of the account's other devices.
    pub async fn request_verification_of(&self, device_id: String) -> Result<(), ClientError> {
        in_runtime(async { Ok(self.app.request_verification_of(&device_id).await?) }).await
    }

    /// Signs other devices of the account out, all at once; the server wants the account's
    /// password.
    pub async fn sign_out_devices(
        &self,
        device_ids: Vec<String>,
        password: String,
    ) -> Result<(), ClientError> {
        in_runtime(async { Ok(self.app.sign_out_devices(&device_ids, &password).await?) }).await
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

    /// Asks the account's other devices to compare emoji with this one.
    pub async fn request_verification(&self) -> Result<(), ClientError> {
        in_runtime(async { Ok(self.app.request_verification().await?) }).await
    }

    /// Asks another person to verify with this account by comparing emoji; the request
    /// travels in the direct chat with them, started if there is none.
    pub async fn request_verification_of_person(&self, user_id: String) -> Result<(), ClientError> {
        in_runtime(async { Ok(self.app.request_verification_of_person(&user_id).await?) }).await
    }

    /// Accepts another device's request to compare emoji.
    pub async fn accept_verification(&self) -> Result<(), ClientError> {
        in_runtime(async { Ok(self.app.accept_verification().await?) }).await
    }

    /// The user says both devices show the same.
    pub async fn confirm_verification(&self) -> Result<(), ClientError> {
        in_runtime(async { Ok(self.app.confirm_verification().await?) }).await
    }

    /// The user says the devices show different things.
    pub async fn reject_verification(&self) -> Result<(), ClientError> {
        in_runtime(async { Ok(self.app.reject_verification().await?) }).await
    }

    /// Cancels a verification that is going on and clears its outcome.
    pub async fn end_verification(&self) {
        in_runtime(async {
            self.app.end_verification().await;
        })
        .await;
    }

    /// Signs this device out. The session string is worthless afterwards.
    pub async fn logout(&self) -> Result<(), ClientError> {
        in_runtime(async { Ok(self.app.logout().await?) }).await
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
                ClientError::from(smaltino_core::Error::Call("the call is over".to_owned()))
            })
    }
}

#[uniffi::export]
impl Call {
    /// Where our own media goes: the SFU's address and a token for it.
    pub async fn own_sfu(&self) -> Result<CallSfu, ClientError> {
        in_runtime(async { Ok(self.handle()?.own_sfu().await?) }).await
    }

    /// Where the media of a member comes from, if it is on an SFU that can be got into.
    pub async fn sfu_of(&self, member_id: String) -> Result<Option<CallSfu>, ClientError> {
        in_runtime(async { Ok(self.handle()?.sfu_of(&member_id).await?) }).await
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
    pub async fn send_text(&self, text: String) -> Result<(), ClientError> {
        in_runtime(async { Ok(self.handle.send_text(&text).await?) }).await
    }

    /// Sends a text message that points at people; with `preview`, what the sender chose
    /// for the preview of its link (one sent along, or none wanted).
    #[uniffi::method(default(preview = None))]
    pub async fn send_message(
        &self,
        text: String,
        mentions: Vec<Mention>,
        preview: Option<OutgoingPreview>,
    ) -> Result<(), ClientError> {
        in_runtime(async {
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
        &self,
        to: String,
        text: String,
        mentions: Vec<Mention>,
        preview: Option<OutgoingPreview>,
    ) -> Result<(), ClientError> {
        in_runtime(async {
            Ok(self
                .handle
                .send_reply_with_preview(&to, &text, &mentions, preview.as_ref())
                .await?)
        })
        .await
    }

    /// A `matrix.to` link to a message, to give to others.
    pub async fn permalink(&self, id: String) -> Result<String, ClientError> {
        in_runtime(async { Ok(self.handle.permalink(&id).await?) }).await
    }

    /// Every version of a message, oldest first: as it was sent, then each correction.
    pub async fn edit_history(&self, id: String) -> Result<Vec<MessageVersion>, ClientError> {
        in_runtime(async { Ok(self.handle.edit_history(&id).await?) }).await
    }

    /// For developer mode: a message's source, as the server sent it and decrypted.
    pub async fn event_source(&self, id: String) -> Result<EventSource, ClientError> {
        in_runtime(async { Ok(self.handle.event_source(&id).await?) }).await
    }

    /// Sends a message on to another room the user is in.
    pub async fn forward(&self, id: String, to_room_id: String) -> Result<(), ClientError> {
        in_runtime(async { Ok(self.handle.forward(&id, &to_room_id).await?) }).await
    }

    /// Forwards messages, in the order given, to each of several rooms, side by side:
    /// `listener` is told how it went in each, as each one's outcome comes; all of them at the
    /// end, in the order of `room_ids` (`TimelineHandle::forward_to_rooms`).
    pub async fn forward_to_rooms(
        &self,
        ids: Vec<String>,
        room_ids: Vec<String>,
        listener: Arc<dyn SentToListener>,
    ) -> Result<Vec<smaltino_core::SentTo>, ClientError> {
        in_runtime(async {
            let told: smaltino_core::Callback<smaltino_core::SentTo> =
                Box::new(move |sent| listener.on_sent(sent));
            Ok(self.handle.forward_to_rooms(&ids, &room_ids, told).await)
        })
        .await
    }

    /// Reports a message to those who run the homeserver.
    pub async fn report(&self, id: String, reason: Option<String>) -> Result<(), ClientError> {
        in_runtime(async { Ok(self.handle.report(&id, reason.as_deref()).await?) }).await
    }

    /// Notes that the conversation was read up to this event and is being left.
    pub async fn mark_left_at(&self, event_id: String) -> Result<(), ClientError> {
        in_runtime(async { Ok(self.handle.mark_left_at(&event_id).await?) }).await
    }

    /// Tries once more to send a message that could not be sent.
    pub async fn retry(&self, id: String) -> Result<(), ClientError> {
        in_runtime(async { Ok(self.handle.retry(&id).await?) }).await
    }

    /// Sends a picture of a pack as a sticker.
    pub async fn send_sticker(&self, image: PackImage) -> Result<(), ClientError> {
        in_runtime(async { Ok(self.handle.send_sticker(image).await?) }).await
    }

    /// Votes in a poll, for the answers with these IDs; with none, takes the vote back.
    pub async fn vote(&self, id: String, answers: Vec<String>) -> Result<(), ClientError> {
        in_runtime(async { Ok(self.handle.vote(&id, answers).await?) }).await
    }

    /// Asks a poll: a question and two to twenty answers; several may be chosen, or who
    /// chose what kept hidden until it has ended.
    #[uniffi::method(default(reply_to = None))]
    pub async fn send_poll(
        &self,
        question: String,
        answers: Vec<String>,
        several: bool,
        hidden: bool,
        reply_to: Option<String>,
    ) -> Result<(), ClientError> {
        in_runtime(async {
            Ok(self
                .handle
                .send_poll_to(&question, &answers, several, hidden, reply_to.as_deref())
                .await?)
        })
        .await
    }

    /// Sends a place: where the user is (`where_i_am`), or a pin placed on the map; in
    /// degrees, with how far off it may be in metres, described in words or not.
    #[uniffi::method(default(reply_to = None))]
    pub async fn send_location(
        &self,
        latitude: f64,
        longitude: f64,
        uncertainty: Option<f64>,
        description: Option<String>,
        where_i_am: bool,
        reply_to: Option<String>,
    ) -> Result<(), ClientError> {
        in_runtime(async {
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
    pub async fn end_poll(&self, id: String) -> Result<(), ClientError> {
        in_runtime(async { Ok(self.handle.end_poll(&id).await?) }).await
    }

    /// Replaces the text of one of the user's own messages, or the caption of a file;
    /// `preview` as in `send_message` (without one, a preview the message had stays where
    /// its link does).
    #[uniffi::method(default(preview = None))]
    pub async fn edit(
        &self,
        id: String,
        text: String,
        preview: Option<OutgoingPreview>,
    ) -> Result<(), ClientError> {
        in_runtime(async {
            Ok(self
                .handle
                .edit_with_preview(&id, &text, preview.as_ref())
                .await?)
        })
        .await
    }

    /// Adds the user's reaction to a message, or takes it back if it is there.
    pub async fn toggle_reaction(&self, id: String, key: String) -> Result<(), ClientError> {
        in_runtime(async { Ok(self.handle.toggle_reaction(&id, &key).await?) }).await
    }

    /// Deletes a message for everyone.
    pub async fn delete_message(&self, id: String) -> Result<(), ClientError> {
        in_runtime(async { Ok(self.handle.delete(&id).await?) }).await
    }

    /// Sends a picture, a video, sound or any other file.
    #[uniffi::method(default(reply_to = None))]
    pub async fn send_file(
        &self,
        file: Attachment,
        reply_to: Option<String>,
    ) -> Result<(), ClientError> {
        in_runtime(async { Ok(self.handle.send_file_to(file, reply_to.as_deref()).await?) }).await
    }

    /// Loads up to `count` older events. Returns true once the beginning of the room has
    /// been reached.
    pub async fn paginate_backwards(&self, count: u16) -> Result<bool, ClientError> {
        in_runtime(async { Ok(self.handle.paginate_backwards(count).await?) }).await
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
    pub async fn paginate_forwards(&self, count: u16) -> Result<bool, ClientError> {
        in_runtime(async { Ok(self.handle.paginate_forwards(count).await?) }).await
    }

    /// Tells the server that everything up to the newest event has been read.
    pub async fn mark_as_read(&self) -> Result<(), ClientError> {
        in_runtime(async { Ok(self.handle.mark_as_read().await?) }).await
    }
}

#[cfg(test)]
mod tests {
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
