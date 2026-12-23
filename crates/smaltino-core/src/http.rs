//! The HTTP client the SDK reaches the server with, on a device (in the browser, the
//! browser's own `fetch` keeps the connections).
//!
//! A connection over HTTP/2 carries every request at once: the sync, what is sent, the
//! keys. When the device loses its network (from Wi-Fi to mobile data, airplane mode, a
//! tunnel), that connection can go dead without anything saying so. Each request on it then
//! waits until its own time is up, its retries go out on the same connection and wait as
//! long, and so does whatever comes after, until the system gives up on the connection:
//! about three minutes in the SDK's report of it (matrix-org/matrix-rust-sdk#7542),
//! "Offline. Reconnecting…" all that time with the network long back.
//!
//! So the client asks the server for a sign of life (an HTTP/2 PING) once it has heard
//! nothing for [`KEEP_ALIVE_INTERVAL`], also when no request is under way, and drops a
//! connection that does not answer within [`KEEP_ALIVE_TIMEOUT`]: what was under way on it
//! fails and is tried again, on a new connection. The SDK's own client does the same since
//! matrix-org/matrix-rust-sdk#7548, with these values; but only the client the SDK builds
//! itself, and the one here is built by the app, on every device. (Over HTTP/1.1, which
//! has no PING, a connection carries one request at a time, and a request that waited in
//! vain takes its connection with it.)
//!
//! A connection nobody uses is closed after [`POOL_IDLE_TIMEOUT`] (reqwest's default is
//! 90 seconds): that is enough for the requests that come together to share one, and it
//! keeps a device from waking its radio for the PINGs of a connection it has no use for,
//! and from trying a connection of an earlier network first.
//!
//! Every request names the app, its build and the system it runs on ([`user_agent`]), not
//! the SDK: a server's log then tells smaltino from the other apps built on
//! matrix-rust-sdk, and one of its devices from another. The app says its build as it
//! starts ([`name_the_app`]).
//!
//! A redirect to plain HTTP is not followed where the app takes HTTPS only
//! (`transport.rs`).
//!
//! What else differs per device stays as it was:
//!
//! - On Android, the check of certificates in `android_tls.rs`. That client agrees on no
//!   protocol with the server (it names none, ALPN), so it speaks HTTP/1.1 to every
//!   server; the PINGs there wait for a server it speaks HTTP/2 with.
//! - Elsewhere (iOS, and the core's tests and tools on a computer), what the SDK's own
//!   client would have: TLS 1.2 or later, the system's check of certificates, and 30
//!   seconds for a request that brings no time of its own (the SDK's requests bring theirs).

use std::{
    sync::{PoisonError, RwLock},
    time::Duration,
};

/// How long a connection may be silent before the server is asked whether it is still there.
pub(crate) const KEEP_ALIVE_INTERVAL: Duration = Duration::from_secs(10);
/// How long the server has to answer that, before the connection is taken for dead.
pub(crate) const KEEP_ALIVE_TIMEOUT: Duration = Duration::from_secs(5);
/// How long a connection that carries no request is kept for the next one.
pub(crate) const POOL_IDLE_TIMEOUT: Duration = Duration::from_secs(30);

/// The system the core was built for, as the user agent names it.
const PLATFORM: &str = if cfg!(target_os = "android") {
    "Android"
} else if cfg!(target_os = "ios") {
    "iOS"
} else {
    "desktop"
};

/// What the app said of itself ([`name_the_app`]): its build, the system's version, and
/// which of the app's processes this is. Nothing said, and the build is `dev`.
static NAMED: RwLock<Option<(String, String, Option<String>)>> = RwLock::new(None);

/// Names the app in every request the core makes from here on, by the clients it builds
/// after this call: `build` is the app's own build number (Android's `versionCode`, iOS's
/// `CFBundleVersion`), `system` the version of the system it runs on (`15`, `26.1`), and
/// `process` which of the app's processes this is, if not the app itself (`notifications`
/// for the iOS extension). Called by the app as it starts, before its first client.
pub fn name_the_app(build: &str, system: &str, process: Option<&str>) {
    let named = (
        build.to_owned(),
        system.to_owned(),
        process.map(str::to_owned),
    );
    *NAMED.write().unwrap_or_else(PoisonError::into_inner) = Some(named);
}

/// The User-Agent of every request the core makes: `smaltino/1351 (Android 15)`,
/// `smaltino/1327 (iOS 26.1; notifications)`, or, where the app said nothing (the core's
/// tests and tools on a computer), `smaltino/dev (desktop)`. The apps send it with their
/// own requests too. The production log collector counts anything with `smaltino` in it
/// as the app, and one that says `desktop` or `bridge` as the core on a computer
/// (docs/PRODLOG.md).
pub fn user_agent() -> String {
    let named = NAMED.read().unwrap_or_else(PoisonError::into_inner);
    match named.as_ref() {
        Some((build, system, process)) => agent(build, PLATFORM, system, process.as_deref()),
        None => agent("", PLATFORM, "", None),
    }
}

/// `smaltino/BUILD (PLATFORM SYSTEM; PROCESS)`, with what is not said left out, and with
/// nothing that a header cannot carry or that would make the parts hard to tell apart.
fn agent(build: &str, platform: &str, system: &str, process: Option<&str>) -> String {
    let kept = |said: &str, also: &[char]| -> String {
        said.chars()
            .filter(|c| c.is_ascii_alphanumeric() || also.contains(c))
            .collect::<String>()
            .trim()
            .to_owned()
    };
    let build = kept(build, &['.', '-', '_', '+']);
    let build = if build.is_empty() { "dev" } else { &build };
    let mut about = platform.to_owned();
    let system = kept(system, &['.', '-', '_', '+']);
    if !system.is_empty() {
        about = format!("{about} {system}");
    }
    let process = process
        .map(|process| kept(process, &['.', '-', '_', ' ']))
        .filter(|process| !process.is_empty());
    if let Some(process) = process {
        about = format!("{about}; {process}");
    }
    format!("smaltino/{build} ({about})")
}

/// The client for a [`matrix_sdk::ClientBuilder::http_client`].
pub(crate) fn client() -> Result<reqwest::Client, String> {
    #[cfg(target_os = "android")]
    let builder = crate::android_tls::builder()?;
    #[cfg(not(target_os = "android"))]
    let builder = reqwest::Client::builder()
        .min_tls_version(reqwest::tls::Version::TLS_1_2)
        .timeout(Duration::from_secs(30));
    keep_alive(builder.user_agent(user_agent()))
        // Redirects followed as reqwest's own rule follows them, but not to plain HTTP where
        // the app takes HTTPS only (`transport.rs`).
        .redirect(reqwest::redirect::Policy::custom(crate::transport::redirect))
        .build()
        .map_err(|e| e.to_string())
}

fn keep_alive(builder: reqwest::ClientBuilder) -> reqwest::ClientBuilder {
    builder
        .http2_keep_alive_interval(KEEP_ALIVE_INTERVAL)
        .http2_keep_alive_timeout(KEEP_ALIVE_TIMEOUT)
        .http2_keep_alive_while_idle(true)
        .pool_idle_timeout(POOL_IDLE_TIMEOUT)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A dead connection is noticed in at most half of the half minute a request waits for
    /// its answer: what was under way on it is tried again, and gets through, in that time.
    #[test]
    fn a_dead_connection_is_noticed_before_a_request_gives_up_on_it() {
        assert!(KEEP_ALIVE_INTERVAL + KEEP_ALIVE_TIMEOUT <= Duration::from_secs(30) / 2);
        // And a silent connection is asked before the pool lets it go.
        assert!(KEEP_ALIVE_INTERVAL < POOL_IDLE_TIMEOUT);
        client().expect("the client builds");
    }

    /// The app, its build, the system and the process, in that order; and the build `dev`
    /// where the app said nothing, as in these tests.
    #[test]
    fn every_request_names_the_app_its_build_and_the_system() {
        assert_eq!(
            agent("1351", "Android", "15", None),
            "smaltino/1351 (Android 15)"
        );
        assert_eq!(
            agent("1327", "iOS", "26.1", None),
            "smaltino/1327 (iOS 26.1)"
        );
        assert_eq!(
            agent("1327", "iOS", "26.1", Some("notifications")),
            "smaltino/1327 (iOS 26.1; notifications)"
        );
        assert_eq!(agent("", "desktop", "", None), "smaltino/dev (desktop)");
        assert_eq!(
            agent("1351", "Android", "", Some("")),
            "smaltino/1351 (Android)"
        );
        // Nothing that would end a header or the parts early.
        assert_eq!(
            agent("13)51\r\n", "Android", "15; x\r\nX-Evil: 1", Some("a)b")),
            "smaltino/1351 (Android 15xX-Evil1; ab)"
        );
        assert_eq!(user_agent(), "smaltino/dev (desktop)");
        // The production log collector knows the app by this word.
        assert!(user_agent().contains("smaltino"));
        reqwest::header::HeaderValue::from_str(&agent("1", "iOS", "26.1", Some("n")))
            .expect("a header can carry it");
    }
}
