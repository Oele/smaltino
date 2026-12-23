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
//!   app from before this rule can have made one;
//! - the addresses of a call (`calls.rs`): the SFU and its token service that the homeserver
//!   offers (MSC4143, its routes or its `.well-known`), looked at before the call is joined
//!   ([`call_transports`]), the SFU of someone else in the call, as their membership names it,
//!   before a token for it is asked ([`may_use_transport`]), and the SFU that a token service
//!   or the homeserver tells the app to connect to, before the app gets it ([`check_sfu`]).
//!   An SFU is reached over WebSocket: `ws://` is plain as `http://` is, `wss://` as secure
//!   as `https://`. What the apps' media libraries connect to comes from here alone.
//!
//! Links (`matrix:`, matrix.to, the project's own) name no homeserver: what they lead to is
//! asked of the server the user signed in at.
//!
//! What is said on a refusal is one sentence ([`crate::Error::NotSecure`]), also where the
//! refusal lies deep in what failed ([`refused`], which `Error::message` asks); for a call,
//! one of its own ([`crate::Error::CallNotSecure`], [`call_error`]), as the server the user
//! signed in at may well be on HTTPS.

use std::{
    net::IpAddr,
    sync::atomic::{AtomicBool, Ordering},
};

use url::{Host, Url};
use vermiculatum::{Transport, livekit};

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
/// allows that, and on the device itself in any case. The same for WebSocket, an SFU's:
/// `wss://` as `https://`, `ws://` as `http://`. Other schemes are not this rule's to
/// refuse: no homeserver has one, and the SDK refuses them itself.
pub(crate) fn may_use(url: &Url, plain_http: bool) -> bool {
    !matches!(url.scheme(), "http" | "ws") || plain_http || on_this_device(url)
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

/// The addresses in a transport of a call (MSC4143) that the app reaches: the SFU's (`url`,
/// over WebSocket), and that of the token service in front of it (`livekit_service_url`,
/// from before homeservers gave out the tokens themselves).
const CALL_ADDRESSES: [&str; 2] = ["url", "livekit_service_url"];

/// Whether a transport of a call may be used: every address in it that the app would reach,
/// as [`may_use`] says. One that is no address is not this rule's to refuse: nothing
/// connects to it.
pub(crate) fn may_use_transport(transport: &Transport, plain_http: bool) -> bool {
    CALL_ADDRESSES
        .iter()
        .filter_map(|name| transport.properties.get(*name)?.as_str())
        .filter_map(|address| Url::parse(address).ok())
        .all(|url| may_use(&url, plain_http))
}

/// Of the transports that the homeserver offers for calls, those the app may use now
/// ([`may_use_transport`]): before the call is joined, so that nothing is asked of one that
/// is refused, nor does our membership name it. [`Error::CallNotSecure`] where it offered an
/// SFU to publish on and none of those is left.
pub(crate) fn call_transports(offered: Vec<Transport>) -> Result<Vec<Transport>> {
    transports_to_use(offered, plain_http_allowed())
}

/// [`call_transports`], where `plain_http` says whether plain HTTP may be used.
fn transports_to_use(offered: Vec<Transport>, plain_http: bool) -> Result<Vec<Transport>> {
    let had_one = livekit::select(&offered).is_some();
    let kept: Vec<Transport> = offered
        .into_iter()
        .filter(|transport| may_use_transport(transport, plain_http))
        .collect();
    if had_one && livekit::select(&kept).is_none() {
        Err(Error::CallNotSecure)
    } else {
        Ok(kept)
    }
}

/// Whether the SFU at `address` may be connected to now, as a token service or the
/// homeserver told it ([`may_use`]); [`Error::CallNotSecure`] where not. One that is no
/// address is not this rule's to refuse: the media library fails on it itself.
pub(crate) fn check_sfu(address: &str) -> Result<()> {
    if may_connect(address, plain_http_allowed()) {
        Ok(())
    } else {
        Err(Error::CallNotSecure)
    }
}

/// [`check_sfu`], where `plain_http` says whether plain HTTP may be used.
fn may_connect(address: &str, plain_http: bool) -> bool {
    Url::parse(address).map_or(true, |url| may_use(&url, plain_http))
}

/// What getting into a call failed with ([`Error::Call`], in vermiculatum's words), or the
/// refusal of plain HTTP where that lay beneath: a redirect of the token service's.
pub(crate) fn call_error<E: std::error::Error + 'static>(error: E) -> Error {
    if refused(&error) {
        Error::CallNotSecure
    } else {
        Error::Call(error.to_string())
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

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
            "wss://sfu.example.org/livekit/sfu",
            "WSS://sfu.example.org",
            "ws://localhost:7880",
            "ws://127.0.0.1:7880/rtc",
            "ws://[::1]:7880",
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
            "ws://sfu.example.org/livekit/sfu",
            "WS://sfu.example.org:7880",
            "ws://10.0.2.2:7880",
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

    fn transport(json: serde_json::Value) -> Transport {
        serde_json::from_value(json).expect("a transport")
    }

    /// A transport of a call is taken where each address in it may be used: the SFU's and
    /// its token service's, as released only over TLS or on the device; a test build takes
    /// them all.
    #[test]
    fn a_call_takes_a_transport_only_where_each_of_its_addresses_may_be_used() {
        for taken in [
            json!({ "type": "m.livekit", "url": "wss://sfu.example.org/livekit/sfu" }),
            json!({ "type": "livekit", "livekit_service_url": "https://jwt.example.org" }),
            json!({ "type": "livekit", "livekit_service_url": "https://jwt.example.org",
                    "url": "wss://sfu.example.org" }),
            json!({ "type": "livekit", "livekit_service_url": "http://localhost:38008/jwt",
                    "url": "ws://localhost:38008/sfu" }),
            json!({ "type": "m.livekit", "url": "ws://127.0.0.1:7880" }),
            // (No address: nothing is reached through it.)
            json!({ "type": "m.livekit", "url": "not an address" }),
            json!({ "type": "full_mesh" }),
        ] {
            assert!(
                may_use_transport(&transport(taken.clone()), false),
                "{taken}"
            );
        }
        for refused in [
            json!({ "type": "m.livekit", "url": "ws://sfu.example.org/livekit/sfu" }),
            json!({ "type": "livekit", "livekit_service_url": "http://jwt.example.org" }),
            json!({ "type": "livekit", "livekit_service_url": "http://jwt.example.org",
                    "url": "wss://sfu.example.org" }),
            json!({ "type": "livekit", "livekit_service_url": "https://jwt.example.org",
                    "url": "ws://sfu.example.org" }),
            json!({ "type": "m.livekit", "url": "WS://192.168.1.10:7880" }),
        ] {
            assert!(
                !may_use_transport(&transport(refused.clone()), false),
                "{refused}"
            );
            assert!(
                may_use_transport(&transport(refused.clone()), true),
                "{refused}"
            );
        }
    }

    /// Of what a homeserver offers for calls, what may be used is kept, in its order; where
    /// it offered an SFU and none of those may be used, the call is refused, and where it
    /// offered none, that is left to the call to say.
    #[test]
    fn a_call_keeps_the_transports_it_may_use_and_is_refused_where_none_is_left() {
        let plain = transport(json!({ "type": "m.livekit", "url": "ws://sfu.example.org" }));
        let secure = transport(json!({ "type": "m.livekit", "url": "wss://sfu.example.org" }));
        let legacy = transport(json!({ "type": "livekit",
                                       "livekit_service_url": "https://jwt.example.org" }));
        let other = transport(json!({ "type": "full_mesh" }));
        let kept = |offered: &[&Transport], plain_http| {
            transports_to_use(offered.iter().map(|&t| t.clone()).collect(), plain_http)
        };
        assert_eq!(
            kept(&[&plain, &secure, &legacy], false).unwrap(),
            [secure.clone(), legacy.clone()]
        );
        assert_eq!(
            kept(&[&legacy, &plain], false).unwrap(),
            std::slice::from_ref(&legacy)
        );
        assert!(matches!(kept(&[&plain], false), Err(Error::CallNotSecure)));
        assert!(matches!(
            kept(&[&plain, &other], false),
            Err(Error::CallNotSecure)
        ));
        assert_eq!(kept(&[], false).unwrap(), Vec::<Transport>::new());
        assert_eq!(
            kept(&[&other], false).unwrap(),
            std::slice::from_ref(&other)
        );
        assert_eq!(
            kept(&[&plain, &secure], true).unwrap(),
            [plain.clone(), secure]
        );
    }

    /// The SFU that a token service or the homeserver names: as released, over TLS or on the
    /// device; in a test build, anywhere.
    #[test]
    fn an_sfu_is_connected_to_only_where_it_may_be() {
        for taken in [
            "wss://sfu.example.org/livekit/sfu",
            "https://sfu.example.org",
            "ws://localhost:7880",
            "ws://127.0.0.1:38008/sfu",
            "not an address",
        ] {
            assert!(may_connect(taken, false), "{taken}");
        }
        for refused in [
            "ws://sfu.example.org",
            "http://sfu.example.org",
            "ws://10.0.2.2:7880",
        ] {
            assert!(!may_connect(refused, false), "{refused}");
            assert!(may_connect(refused, true), "{refused}");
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
        let deep = || Over(Box::new(Over(Box::new(PlainHttp))));
        assert!(refused(&deep()));
        assert!(matches!(sign_in_error(deep()), Error::NotSecure));
        assert!(matches!(call_error(deep()), Error::CallNotSecure));
        let other = || Over(Box::new(std::io::Error::other("connection refused")));
        assert!(!refused(&other()));
        assert!(matches!(sign_in_error(other()), Error::SignIn(_)));
        assert!(matches!(call_error(other()), Error::Call(_)));
    }
}
