//! Which servers the app reaches without TLS: in a released app, only one on the device
//! itself (decided 2026-12-22).
//!
//! Over plain HTTP the password, the tokens and what every request says cross the network
//! for anyone on the way to read, and anyone on the way can answer in the server's place. A
//! released app (the web app as published, Android's release build, iOS's Release builds, as
//! the App Store has them) therefore takes `https://` homeservers only, but for a server on
//! the device itself (`localhost`, 127.0.0.0/8, `::1`), which someone may run for themselves:
//! what goes to it never leaves the device. The apps' development and test builds allow plain HTTP
//! ([`allow_plain_http`]): the lab servers they are tested against speak it. Without that
//! call the rule holds, so that a process that was not told (an extension, a service
//! worker) is no weaker than the app.
//!
//! The rule is held where a server's address comes in, before anything is asked there:
//!
//! - typed, as a name or an address (`app::build_client`), also when the server is only
//!   asked how one signs in there (`oauth::sign_in_ways`), and the server that a scanned QR
//!   code names (`qrlogin.rs`, through `build_client`);
//! - what a name leads to through `.well-known`: looked at before the server it leads to is
//!   asked anything (`app::build_client`);
//! - a redirect, of any request the core makes on a device ([`redirect`]); in the browser
//!   the page's own rules refuse a redirect to plain HTTP (mixed content);
//! - the server's sign-in page (OAuth 2.0), where the user is sent (`oauth.rs`);
//! - a kept session whose server is on plain HTTP: it is not resumed, and is left as it is
//!   (`app::build_client`, as the app resumes, signs in again as the same device, or is
//!   woken for a notification): its keys may hold messages that are nowhere else, which
//!   deleting it would lose for good, and the user can still let it go (sign out). Only an
//!   app from before this rule can have made one.
//!
//! Links (`matrix:`, matrix.to, the project's own) name no homeserver: what they lead to is
//! asked of the server the user signed in at.
//!
//! What is said on a refusal is one sentence ([`crate::Error::NotSecure`]), also where the
//! refusal lies deep in what failed ([`refused`], which `Error::message` asks).

use std::{
    net::IpAddr,
    sync::atomic::{AtomicBool, Ordering},
};

use url::{Host, Url};

use crate::{Error, Result};

/// Whether plain HTTP may be used with servers elsewhere than on the device: in the apps'
/// development and test builds.
static PLAIN_HTTP: AtomicBool = AtomicBool::new(false);

/// Says whether this build of the app may use plain HTTP with servers that are not on the
/// device: `true` in development and test builds, which are tried against the lab servers,
/// and never in a released one. Called by the app as it starts, before its first client;
/// without the call it may not. (A test of the released behaviour calls it with `false`.)
pub fn allow_plain_http(allowed: bool) {
    PLAIN_HTTP.store(allowed, Ordering::Relaxed);
}

/// Whether [`allow_plain_http`] allowed it.
pub(crate) fn plain_http_allowed() -> bool {
    PLAIN_HTTP.load(Ordering::Relaxed)
}

/// Whether a server at `url` may be used: over HTTPS, over plain HTTP where `plain_http`
/// allows that, and on the device itself in any case. Other schemes are not this rule's to
/// refuse: no homeserver has one, and the SDK refuses them itself.
pub(crate) fn may_use(url: &Url, plain_http: bool) -> bool {
    url.scheme() != "http" || plain_http || on_this_device(url)
}

/// Whether `url` names this device itself: `localhost`, an address in 127.0.0.0/8, or `::1`
/// (also written as an IPv4 address within IPv6).
fn on_this_device(url: &Url) -> bool {
    match url.host() {
        Some(Host::Domain(name)) => name
            .strip_suffix('.')
            .unwrap_or(name)
            .eq_ignore_ascii_case("localhost"),
        Some(Host::Ipv4(ip)) => ip.is_loopback(),
        Some(Host::Ipv6(ip)) => IpAddr::V6(ip).to_canonical().is_loopback(),
        None => false,
    }
}

/// Whether what the user typed (or a QR code named) as the server may be asked: a name is
/// asked over HTTPS, as is an `https://` address; an `http://` one only where
/// [`may_use`] says so. In any case of letters, as `HTTP://` is plain HTTP too.
pub(crate) fn may_ask_typed(typed: &str, plain_http: bool) -> bool {
    let typed = typed.trim();
    let plain = typed
        .get(..7)
        .is_some_and(|start| start.eq_ignore_ascii_case("http://"));
    !plain || plain_http || Url::parse(typed).is_ok_and(|url| on_this_device(&url))
}

/// [`may_ask_typed`], as the app is allowed now; [`Error::NotSecure`] where not.
pub(crate) fn check_typed(typed: &str) -> Result<()> {
    if may_ask_typed(typed, plain_http_allowed()) {
        Ok(())
    } else {
        Err(Error::NotSecure)
    }
}

/// [`may_use`], as the app is allowed now; [`Error::NotSecure`] where not.
pub(crate) fn check(url: &Url) -> Result<()> {
    if may_use(url, plain_http_allowed()) {
        Ok(())
    } else {
        Err(Error::NotSecure)
    }
}

/// As [`check`], for an address as it was kept: one that is no address is left to whoever
/// reads it next, to say so.
pub(crate) fn check_kept(address: &str) -> Result<()> {
    Url::parse(address).map_or(Ok(()), |url| check(&url))
}

/// What a redirect to plain HTTP was refused with ([`redirect`]), for [`refused`] to find.
#[derive(Debug)]
pub(crate) struct PlainHttp;

impl std::fmt::Display for PlainHttp {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("a redirect to plain HTTP was refused")
    }
}

impl std::error::Error for PlainHttp {}

/// How many redirects in a row are followed: as many as reqwest's own rule follows (the first
/// address in `previous` is the one asked, not a redirect).
#[cfg(not(target_family = "wasm"))]
const REDIRECTS: usize = 10;

/// What the client does with a redirect (`http.rs`): follows it, as reqwest's own rule does,
/// unless it leads to plain HTTP that [`may_use`] refuses now.
#[cfg(not(target_family = "wasm"))]
pub(crate) fn redirect(attempt: reqwest::redirect::Attempt) -> reqwest::redirect::Action {
    if attempt.previous().len() > REDIRECTS {
        attempt.error("too many redirects")
    } else if may_use(attempt.url(), plain_http_allowed()) {
        attempt.follow()
    } else {
        attempt.error(PlainHttp)
    }
}

/// Whether `error` came of a redirect refused by [`redirect`], however deep in it.
pub(crate) fn refused(error: &(dyn std::error::Error + 'static)) -> bool {
    let mut cause = Some(error);
    while let Some(error) = cause {
        if error.is::<PlainHttp>() {
            return true;
        }
        cause = error.source();
    }
    false
}

/// What a sign-in failed with, in the SDK's words ([`Error::SignIn`]), or the refusal of plain
/// HTTP where that lay beneath.
pub(crate) fn sign_in_error<E: std::error::Error + 'static>(error: E) -> Error {
    if refused(&error) {
        Error::NotSecure
    } else {
        Error::SignIn(error.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn usable(url: &str, plain_http: bool) -> bool {
        may_use(&Url::parse(url).expect("an address"), plain_http)
    }

    /// A released app takes servers over HTTPS, and over plain HTTP only one on the device
    /// itself; a test build takes them all.
    #[test]
    fn a_released_app_takes_plain_http_only_from_this_device() {
        for released in [
            "https://example.org",
            "https://example.org:8448/",
            "https://192.168.1.10",
            "http://localhost:8008",
            "http://LOCALHOST:8008/",
            "http://localhost.:8008",
            "http://127.0.0.1:8008",
            "http://127.1.2.3",
            "http://[::1]:8008",
            "http://[::ffff:127.0.0.1]:8008",
        ] {
            assert!(usable(released, false), "{released} is to be taken");
        }
        for refused in [
            "http://example.org",
            "http://example.org:8008/",
            "http://192.168.1.10:8008",
            "http://10.0.2.2:8008",
            "http://[fe80::1]:8008",
            "http://[::ffff:192.168.1.10]",
            "http://localhost.example.org",
            "http://127.0.0.1.example.org",
            "http://notlocalhost",
        ] {
            assert!(!usable(refused, false), "{refused} is to be refused");
            assert!(usable(refused, true), "{refused} is taken in a test build");
        }
    }

    /// What is typed: a name goes over HTTPS, so it is asked; an `http://` address only where
    /// the server may be used, in whatever case it is written.
    #[test]
    fn a_typed_name_is_asked_and_a_typed_plain_address_only_where_it_may_be() {
        for asked in [
            "example.org",
            " example.org ",
            "https://example.org",
            "HTTPS://example.org",
            "http://localhost:8008",
            "http://127.0.0.1:38008",
            "localhost:8008",
            "",
            "ht",
        ] {
            assert!(may_ask_typed(asked, false), "{asked:?} is to be asked");
        }
        for refused in [
            "http://example.org",
            " http://example.org",
            "HTTP://example.org",
            "Http://192.168.1.10:8008",
            "http://",
            "http://exa mple.org",
        ] {
            assert!(
                !may_ask_typed(refused, false),
                "{refused:?} is to be refused"
            );
            assert!(
                may_ask_typed(refused, true),
                "{refused:?} is asked in a test build"
            );
        }
    }

    /// The refusal is found however deep it lies in what failed, and only there.
    #[test]
    fn a_refused_redirect_is_found_beneath_what_failed() {
        #[derive(Debug)]
        struct Over(Box<dyn std::error::Error + 'static>);
        impl std::fmt::Display for Over {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("error sending request")
            }
        }
        impl std::error::Error for Over {
            fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
                Some(&*self.0)
            }
        }
        let deep = Over(Box::new(Over(Box::new(PlainHttp))));
        assert!(refused(&deep));
        assert!(matches!(sign_in_error(deep), Error::NotSecure));
        let other = Over(Box::new(std::io::Error::other("connection refused")));
        assert!(!refused(&other));
        assert!(matches!(sign_in_error(other), Error::SignIn(_)));
    }
}
