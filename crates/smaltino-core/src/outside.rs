//! Asking a service that is not the user's homeserver for something of its that the user
//! wants: the emoji of a Mastodon server, a sticker pack of Signal's (`stickers/`).
//!
//! It learns the network address of who asks, and what is asked for. So nothing is asked
//! before the user says so, the interface names the service first, and what goes there is
//! the question and nothing else: no account, no cookie, no page the user came from, and of
//! the app its bare name (some servers turn away who gives none).
//!
//! What it answers is a stranger's word:
//!
//! - It is asked over HTTPS only, by a name of the internet's: no number, and no name of a
//!   home network's ([`reachable`]). A redirect is held to the same, and there are few.
//! - On a device, a name is looked up here, and only its addresses on the internet are gone
//!   to ([`OnTheInternet`]): one that leads into the user's own network would have the app
//!   ask what a stranger wants asked there. A browser keeps that watch itself, and lets a
//!   page look nothing up.
//! - What comes is read up to a size and for a time, both said by who asks ([`Outside::fetch`]).
//!
//! In a browser the service must allow other websites to read its answer (CORS). Where it
//! does not, that is all the browser says, and [`Problem::NoAnswer`] says what to do instead.

use std::{collections::HashMap, sync::Mutex, time::Duration};

use futures_util::StreamExt;
use matrix_sdk::{reqwest, timeout::timeout};
use url::{Host, Url};

use crate::{Error, words::t, words::t_with};

/// How many redirects in a row are followed.
#[cfg(not(target_family = "wasm"))]
const REDIRECTS: usize = 3;

/// How much of what was fetched is kept for being asked for again: a picture that was shown
/// is the one that goes into the pack.
const KEPT_AT_MOST: usize = 8 * 1024 * 1024;

/// Endings that name something within a network, not on the internet.
const WITHIN: [&str; 7] = [
    "localhost",
    "local",
    "internal",
    "lan",
    "home",
    "home.arpa",
    "localdomain",
];

/// Why there is nothing to read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Problem {
    /// Not an address that is asked.
    NotReachable,
    /// No connection, none that is safe, or no answer in time; in a browser, also one that
    /// the page may not read.
    NoAnswer,
    /// It answered with this status instead.
    Refused(u16),
    TooLarge,
}

impl Problem {
    /// In words, about `server`.
    pub(crate) fn about(self, server: &str) -> Error {
        let server: &dyn std::fmt::Display = &server;
        Error::Outside(match self {
            Self::NotReachable => t("that is not the name of a server on the internet"),
            Self::NoAnswer if cfg!(target_family = "wasm") => t_with(
                "your browser got no answer from {server} that it may read: not every server lets other websites ask. The app on a device can ask it, and pictures you have can be imported as files or a ZIP",
                &[("server", server)],
            ),
            Self::NoAnswer => t_with("{server} could not be reached", &[("server", server)]),
            Self::Refused(status) => t_with(
                "{server} answered {status}",
                &[("server", server), ("status", &status)],
            ),
            Self::TooLarge => t_with("what {server} sent is too large", &[("server", server)]),
        })
    }
}

/// Whether an address is one to ask: over HTTPS, of a name on the internet. With `open`, in
/// the apps' development and test builds (`transport.rs`), any over HTTP or HTTPS, for the
/// stand-ins of the tests.
pub(crate) fn reachable(url: &Url, open: bool) -> bool {
    if open {
        return matches!(url.scheme(), "http" | "https");
    }
    let Some(Host::Domain(name)) = url.host() else {
        return false;
    };
    let name = name.strip_suffix('.').unwrap_or(name).to_ascii_lowercase();
    url.scheme() == "https"
        && url.username().is_empty()
        && url.password().is_none()
        && name.contains('.')
        && !WITHIN.iter().any(|end| {
            name.strip_suffix(end)
                .is_some_and(|before| before.ends_with('.'))
        })
}

/// Whether a redirect to `url`, after `before` others, is followed.
#[cfg(not(target_family = "wasm"))]
fn follows(before: usize, url: &Url, open: bool) -> bool {
    before <= REDIRECTS && reachable(url, open)
}

/// Whether an address is one on the internet: not this device's, nor a private network's, a
/// link's, or one set aside for something else. (The push gateway has the same rule,
/// `smaltino-push`.)
#[cfg(not(target_family = "wasm"))]
fn on_the_internet(ip: std::net::IpAddr) -> bool {
    use std::net::IpAddr;
    match ip {
        IpAddr::V4(ip) => {
            let [a, b, c, _] = ip.octets();
            !(ip.is_unspecified()
                || ip.is_loopback()
                || ip.is_private()
                || ip.is_link_local()
                || ip.is_broadcast()
                || ip.is_documentation()
                || ip.is_multicast()
                // "This network", and what is reserved for the future.
                || a == 0
                || a >= 240
                // Shared between a carrier's customers (RFC 6598).
                || (a == 100 && (64..128).contains(&b))
                // The IETF's own (RFC 6890), and for measuring networks (RFC 2544).
                || (a == 192 && b == 0 && c == 0)
                || (a == 198 && (18..20).contains(&b)))
        }
        IpAddr::V6(ip) => {
            if let Some(ip) = ip.to_ipv4_mapped() {
                return on_the_internet(IpAddr::V4(ip));
            }
            let s = ip.segments();
            // A mobile network without IPv4 leads there through NAT64: the IPv4 address
            // stands at the end.
            if s[..6] == [0x64, 0xff9b, 0, 0, 0, 0] {
                let end = (u32::from(s[6]) << 16) | u32::from(s[7]);
                return on_the_internet(IpAddr::V4(end.into()));
            }
            // What the internet's addresses are given out from, which leaves out this device's,
            // a private network's, a link's, and an IPv4 address written as one of these
            // (`::127.0.0.1`, `::ffff:0:10.0.0.1`, a network's own NAT64).
            (s[0] & 0xe000) == 0x2000
                // The IETF's own in it (with Teredo, which has an IPv4 address inside), 6to4
                // (which has one too), and what is for documentation.
                && !(s[0] == 0x2001 && s[1] < 0x0200)
                && s[0] != 0x2002
                && !(s[0] == 0x2001 && s[1] == 0x0db8)
                && !(s[0] == 0x3fff && s[1] < 0x1000)
        }
    }
}

/// Looks a name up as the system does, and gives its addresses on the internet only; one with
/// none is not reached.
#[cfg(not(target_family = "wasm"))]
struct OnTheInternet;

#[cfg(not(target_family = "wasm"))]
impl reqwest::dns::Resolve for OnTheInternet {
    fn resolve(&self, name: reqwest::dns::Name) -> reqwest::dns::Resolving {
        Box::pin(async move {
            let found: Vec<std::net::SocketAddr> = tokio::net::lookup_host((name.as_str(), 0))
                .await?
                .filter(|address| on_the_internet(address.ip()))
                .collect();
            if found.is_empty() {
                return Err("no address on the internet".into());
            }
            let found: reqwest::dns::Addrs = Box::new(found.into_iter());
            Ok(found)
        })
    }
}

/// The client that asks: another than the homeserver's (`http.rs`), with nothing of the
/// account in it.
#[cfg(not(target_family = "wasm"))]
fn client(open: bool) -> std::result::Result<reqwest::Client, String> {
    #[cfg(target_os = "android")]
    let builder = crate::android_tls::builder()?;
    #[cfg(not(target_os = "android"))]
    let builder = reqwest::Client::builder().min_tls_version(reqwest::tls::Version::TLS_1_2);
    let builder = builder
        .user_agent("Smaltino")
        .referer(false)
        .pool_idle_timeout(crate::http::POOL_IDLE_TIMEOUT)
        .redirect(reqwest::redirect::Policy::custom(move |attempt| {
            // (The first of those before is the address that was asked.)
            if follows(attempt.previous().len(), attempt.url(), open) {
                attempt.follow()
            } else {
                attempt.error("a redirect that is not followed")
            }
        }));
    let builder = if open {
        builder
    } else {
        builder.dns_resolver(std::sync::Arc::new(OnTheInternet))
    };
    builder.build().map_err(|e| e.to_string())
}

/// In a browser, its own `fetch`: what differs is said with each request.
#[cfg(target_family = "wasm")]
#[allow(clippy::unnecessary_wraps)] // as on a device
fn client(_open: bool) -> std::result::Result<reqwest::Client, String> {
    Ok(reqwest::Client::new())
}

/// Asks services outside the homeserver, and keeps a little of what they answered.
pub(crate) struct Outside {
    http: reqwest::Client,
    open: bool,
    kept: Mutex<HashMap<Url, Vec<u8>>>,
}

impl Outside {
    /// With `open`, as [`reachable`] has it.
    pub(crate) fn new(open: bool) -> std::result::Result<Self, Problem> {
        let http = client(open).map_err(|e| {
            tracing::warn!("no client to ask other services with: {e}");
            Problem::NoAnswer
        })?;
        Ok(Self {
            http,
            open,
            kept: Mutex::default(),
        })
    }

    /// Whether `url` is one that would be asked ([`reachable`]).
    pub(crate) fn would_ask(&self, url: &Url) -> bool {
        reachable(url, self.open)
    }

    /// What is at `url`: no more than `at_most` bytes of it, `within` this time.
    pub(crate) async fn fetch(
        &self,
        url: &Url,
        at_most: usize,
        within: Duration,
    ) -> std::result::Result<Vec<u8>, Problem> {
        if !self.would_ask(url) {
            return Err(Problem::NotReachable);
        }
        timeout(self.read(url, at_most), within)
            .await
            .unwrap_or(Err(Problem::NoAnswer))
    }

    /// As [`Outside::fetch`], and kept: asked for again, it is not fetched again.
    pub(crate) async fn fetch_kept(
        &self,
        url: &Url,
        at_most: usize,
        within: Duration,
    ) -> std::result::Result<Vec<u8>, Problem> {
        if let Ok(kept) = self.kept.lock()
            && let Some(bytes) = kept.get(url)
        {
            return Ok(bytes.clone());
        }
        let bytes = self.fetch(url, at_most, within).await?;
        if let Ok(mut kept) = self.kept.lock()
            && kept.values().map(Vec::len).sum::<usize>() + bytes.len() <= KEPT_AT_MOST
        {
            kept.insert(url.clone(), bytes.clone());
        }
        Ok(bytes)
    }

    /// Lets go of what is kept.
    pub(crate) fn forget(&self) {
        if let Ok(mut kept) = self.kept.lock() {
            kept.clear();
        }
    }

    async fn read(&self, url: &Url, at_most: usize) -> std::result::Result<Vec<u8>, Problem> {
        let question = self.http.get(url.clone());
        // (A page's cookies and address go nowhere.)
        #[cfg(target_family = "wasm")]
        let question = question
            .fetch_credentials_omit()
            .fetch_referrer_policy("no-referrer");
        let answer = question.send().await.map_err(|e| {
            tracing::warn!("no answer from outside: {}", e.without_url());
            Problem::NoAnswer
        })?;
        // (A browser has followed redirects by its own rules.)
        if !self.would_ask(answer.url()) {
            return Err(Problem::NotReachable);
        }
        if !answer.status().is_success() {
            return Err(Problem::Refused(answer.status().as_u16()));
        }
        if answer
            .content_length()
            .is_some_and(|length| length > at_most as u64)
        {
            return Err(Problem::TooLarge);
        }
        // Counted as it comes, unpacked: what the answer says of its size proves nothing.
        let mut parts = answer.bytes_stream();
        let mut bytes = Vec::new();
        while let Some(part) = parts.next().await {
            let part = part.map_err(|_| Problem::NoAnswer)?;
            if bytes.len() + part.len() > at_most {
                return Err(Problem::TooLarge);
            }
            bytes.extend_from_slice(&part);
        }
        Ok(bytes)
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use url::Url;
    use wiremock::{Mock, MockServer, ResponseTemplate, matchers::path};

    use super::*;

    const SOON: Duration = Duration::from_secs(5);

    fn at(server: &MockServer, path: &str) -> Url {
        Url::parse(&server.uri()).unwrap().join(path).unwrap()
    }

    async fn answers(server: &MockServer, at: &str, answer: ResponseTemplate) {
        Mock::given(path(at))
            .respond_with(answer)
            .mount(server)
            .await;
    }

    #[test]
    fn only_names_on_the_internet_are_asked_and_only_safely() {
        let ask = |url: &str| reachable(&Url::parse(url).unwrap(), false);
        for url in [
            "https://example.social/api",
            "https://files.example.social:8443/a.png",
            "https://xn--bcher-kva.example/",
            "https://home.example.org/",
        ] {
            assert!(ask(url), "{url}");
        }
        for url in [
            "http://example.social/",
            "ftp://example.social/",
            "https://router/",
            "https://localhost/",
            "https://printer.local/",
            "https://PRINTER.LOCAL./",
            "https://nas.home.arpa/",
            "https://a.localhost/",
            "https://192.168.1.1/",
            "https://8.8.8.8/",
            "https://0x7f.1/",
            "https://2130706433/",
            "https://[::1]/",
            "https://[2606:4700::1]/",
            "https://me:secret@example.social/",
        ] {
            assert!(!ask(url), "{url}");
        }
    }

    #[test]
    fn a_name_leads_to_addresses_on_the_internet_only() {
        for ip in [
            "1.1.1.1",
            "2606:4700::1111",
            "2001:4860:4860::8888",
            "2a00:1450::1",
            "64:ff9b::101:101",
        ] {
            assert!(on_the_internet(ip.parse().unwrap()), "{ip}");
        }
        for ip in [
            "127.0.0.1",
            "10.0.0.1",
            "172.16.4.1",
            "192.168.1.1",
            "169.254.169.254",
            "100.64.0.1",
            "0.0.0.0",
            "255.255.255.255",
            "::1",
            "::ffff:10.0.0.1",
            "::127.0.0.1",
            "64:ff9b::a00:1",
            "64:ff9b:1::101:101",
            "::ffff:0:10.0.0.1",
            "2002:7f00:1::",
            "2002:a00:1::1",
            "2001:0:7f00:1::1",
            "2001:db8::1",
            "3fff:12::1",
            "100::1",
            "fd00::1",
            "fe80::1",
            "fec0::1",
            "ff02::1",
            "::",
        ] {
            assert!(!on_the_internet(ip.parse().unwrap()), "{ip}");
        }
    }

    /// The rules hold for the client itself, not only for the address it starts from.
    #[tokio::test]
    async fn a_name_that_leads_home_is_not_gone_to() {
        let server = MockServer::builder().start().await;
        let outside = Outside::new(false).unwrap();
        // (Looked up by the system, `localhost` is this device.)
        let home = Url::parse(&format!("http://localhost:{}/", server.address().port())).unwrap();
        assert!(outside.http.get(home).send().await.is_err());
        // A name that is asked by its looks, and is not there at all.
        let nowhere = Url::parse("https://nothing.invalid/").unwrap();
        let answer = outside.fetch(&nowhere, 10, SOON).await;
        assert_eq!(answer, Err(Problem::NoAnswer));
        assert_eq!(server.received_requests().await.unwrap().len(), 0);
    }

    #[tokio::test]
    async fn an_answer_is_read_up_to_a_size_and_for_a_time() {
        let server = MockServer::builder().start().await;
        let outside = Outside::new(true).unwrap();
        answers(
            &server,
            "/ten",
            ResponseTemplate::new(200).set_body_bytes([7; 10]),
        )
        .await;
        let ten = at(&server, "/ten");
        assert_eq!(outside.fetch(&ten, 10, SOON).await, Ok(vec![7; 10]));
        assert_eq!(outside.fetch(&ten, 9, SOON).await, Err(Problem::TooLarge));
        let late = ResponseTemplate::new(200).set_delay(SOON);
        answers(&server, "/late", late).await;
        assert_eq!(
            outside
                .fetch(&at(&server, "/late"), 9, Duration::from_millis(200))
                .await,
            Err(Problem::NoAnswer)
        );
        answers(&server, "/none", ResponseTemplate::new(404)).await;
        assert_eq!(
            outside.fetch(&at(&server, "/none"), 9, SOON).await,
            Err(Problem::Refused(404))
        );
    }

    /// One that does not say how large it is, and goes on.
    #[tokio::test]
    async fn an_answer_without_an_end_is_cut_off() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let door = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = door.local_addr().unwrap().port();
        let sent = tokio::spawn(async move {
            let (mut line, _) = door.accept().await.unwrap();
            let _ = line.read(&mut [0; 1024]).await;
            let _ = line.write_all(b"HTTP/1.1 200 OK\r\n\r\n").await;
            let mut sent = 0;
            while line.write_all(&[7; 1024]).await.is_ok() {
                sent += 1024;
            }
            sent
        });
        let url = Url::parse(&format!("http://127.0.0.1:{port}/")).unwrap();
        let outside = Outside::new(true).unwrap();
        assert_eq!(
            outside.fetch(&url, 100_000, SOON).await,
            Err(Problem::TooLarge)
        );
        drop(outside);
        // (The connection was let go of: no more came than what lay ready.)
        timeout(sent, SOON).await.unwrap().unwrap();
    }

    #[tokio::test]
    async fn redirects_are_few_and_go_only_where_may_be_asked() {
        let server = MockServer::builder().start().await;
        let outside = Outside::new(true).unwrap();
        for n in 0..5 {
            let on = ResponseTemplate::new(302).insert_header("location", format!("/{}", n + 1));
            answers(&server, &format!("/{n}"), on).await;
        }
        answers(
            &server,
            "/5",
            ResponseTemplate::new(200).set_body_bytes([1]),
        )
        .await;
        assert_eq!(
            outside.fetch(&at(&server, "/2"), 9, SOON).await,
            Ok(vec![1])
        );
        assert_eq!(
            outside.fetch(&at(&server, "/1"), 9, SOON).await,
            Err(Problem::NoAnswer)
        );
        // A released app is not led out of HTTPS, nor into the home network.
        let follows = |to: &str| follows(1, &Url::parse(to).unwrap(), false);
        assert!(follows("https://files.example.social/a.png"));
        for to in [
            "http://files.example.social/a.png",
            "https://192.168.1.1/",
            "https://router/",
        ] {
            assert!(!follows(to), "{to}");
        }
        let away = ResponseTemplate::new(302).insert_header("location", "ftp://example.org/");
        answers(&server, "/away", away).await;
        assert!(outside.fetch(&at(&server, "/away"), 9, SOON).await.is_err());
    }

    #[tokio::test]
    async fn nothing_of_the_user_goes_along_and_what_came_is_kept_a_while() {
        let server = MockServer::builder().start().await;
        let outside = Outside::new(true).unwrap();
        let cookie = ResponseTemplate::new(200)
            .insert_header("set-cookie", "who=me")
            .set_body_bytes([1]);
        answers(&server, "/a", cookie).await;
        let url = at(&server, "/a");
        for _ in 0..2 {
            outside.fetch(&url, 9, SOON).await.unwrap();
        }
        for request in server.received_requests().await.unwrap() {
            let mut names: Vec<_> = request.headers.keys().map(AsRef::<str>::as_ref).collect();
            names.sort_unstable();
            assert_eq!(names, ["accept", "accept-encoding", "host", "user-agent"]);
            assert_eq!(request.headers["user-agent"], "Smaltino");
        }
        for _ in 0..2 {
            assert_eq!(outside.fetch_kept(&url, 9, SOON).await, Ok(vec![1]));
        }
        assert_eq!(server.received_requests().await.unwrap().len(), 3);
        outside.forget();
        outside.fetch_kept(&url, 9, SOON).await.unwrap();
        assert_eq!(server.received_requests().await.unwrap().len(), 4);
    }
}
