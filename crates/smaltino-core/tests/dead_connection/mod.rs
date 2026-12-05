//! A front for the lab server that speaks HTTP/2 over TLS, as nginx does before a real
//! homeserver, and that can make the connections it has so far go dead.
//!
//! The lab servers speak HTTP/1.1 without TLS, and a client agrees on HTTP/2 with a server
//! only in the TLS handshake (ALPN). This front offers nothing else: a client that does not
//! speak HTTP/2 does not get in. What it is asked, it asks the lab server, over HTTP/1.1.
//!
//! A dead connection here is one the front stops reading from and writing to, both ways,
//! without closing it: to the client it is a connection whose network went away, which
//! says nothing. Connections made after that go through as before: the network is back.
//! (The system on this side still acknowledges what arrives, so the client's system never
//! gives up on the connection: where a network is really gone, nothing is acknowledged, and
//! reqwest has Linux and Android give up after 30 seconds of that; iOS gives up after
//! minutes. What is tested is what the client itself notices, whatever its system does.)

use std::{
    convert::Infallible,
    io,
    path::{Path, PathBuf},
    pin::Pin,
    process::Command,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    task::{Context, Poll},
};

use http_body_util::{BodyExt, Full};
use hyper::{
    Request, Response,
    body::{Bytes, Incoming},
    service::service_fn,
};
use hyper_util::rt::{TokioExecutor, TokioIo};
use tokio::{
    io::{AsyncRead, AsyncWrite, ReadBuf},
    net::{TcpListener, TcpStream},
};
use tokio_rustls::{
    TlsAcceptor,
    rustls::{
        self,
        pki_types::{CertificateDer, PrivateKeyDer, pem::PemObject},
    },
};

/// Makes a certificate for `localhost`, and its key, in `dir`, and returns the
/// certificate's path. (`openssl`, as the lab's scripts use it: no crate here makes one.)
pub fn make_certificate(dir: &Path) -> PathBuf {
    let (certificate, key) = (dir.join("front.pem"), dir.join("front.key"));
    let made = Command::new("openssl")
        .args(["req", "-x509", "-newkey", "ec", "-pkeyopt", "ec_paramgen_curve:prime256v1"])
        .args(["-nodes", "-days", "2", "-subj", "/CN=localhost"])
        .args(["-addext", "subjectAltName=DNS:localhost"])
        // Its own issuer, and the certificate of a server, not of an authority: what is
        // checked is the name and the key.
        .args(["-addext", "basicConstraints=critical,CA:FALSE"])
        .arg("-keyout")
        .arg(&key)
        .arg("-out")
        .arg(&certificate)
        .output()
        .expect("openssl to run");
    assert!(
        made.status.success(),
        "openssl made no certificate: {}",
        String::from_utf8_lossy(&made.stderr)
    );
    certificate
}

pub struct Front {
    url: String,
    lines: Arc<Lines>,
    accepting: tokio::task::JoinHandle<()>,
}

#[derive(Default)]
struct Lines {
    /// How many connections the front took so far; the number of the next one.
    taken: AtomicU64,
    /// The connections numbered below this are dead.
    dead_below: AtomicU64,
}

impl Front {
    /// Starts the front for `lab` with the certificate that [`make_certificate`] made in
    /// `dir`.
    pub async fn start(lab: &str, dir: &Path) -> Self {
        let certificate = CertificateDer::pem_file_iter(dir.join("front.pem"))
            .expect("the certificate")
            .collect::<Result<Vec<_>, _>>()
            .expect("the certificate");
        let key = PrivateKeyDer::from_pem_file(dir.join("front.key")).expect("the key");
        let mut tls = rustls::ServerConfig::builder_with_provider(Arc::new(
            rustls::crypto::aws_lc_rs::default_provider(),
        ))
        .with_safe_default_protocol_versions()
        .expect("TLS versions")
        .with_no_client_auth()
        .with_single_cert(certificate, key)
        .expect("the certificate and its key");
        tls.alpn_protocols = vec![b"h2".to_vec()];
        let acceptor = TlsAcceptor::from(Arc::new(tls));
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("a port");
        let url = format!(
            "https://localhost:{}",
            listener.local_addr().expect("its address").port()
        );
        let forward = Forward {
            lab: lab.trim_end_matches('/').to_owned(),
            own: url.clone(),
            http: reqwest::Client::new(),
        };
        let lines = Arc::new(Lines::default());
        let accepting = tokio::spawn({
            let lines = lines.clone();
            async move {
                loop {
                    let Ok((stream, _)) = listener.accept().await else {
                        continue;
                    };
                    let _ = stream.set_nodelay(true);
                    let line = Line {
                        stream,
                        number: lines.taken.fetch_add(1, Ordering::SeqCst),
                        lines: lines.clone(),
                    };
                    let (acceptor, forward) = (acceptor.clone(), forward.clone());
                    tokio::spawn(async move {
                        let Ok(tls) = acceptor.accept(line).await else {
                            return;
                        };
                        let service = service_fn(move |request| forward.clone().pass(request));
                        let _ = hyper::server::conn::http2::Builder::new(TokioExecutor::new())
                            .serve_connection(TokioIo::new(tls), service)
                            .await;
                    });
                }
            }
        });
        Self {
            url,
            lines,
            accepting,
        }
    }

    /// The address to use as the homeserver.
    pub fn url(&self) -> &str {
        &self.url
    }

    /// How many connections clients have made to the front so far.
    pub fn connections(&self) -> u64 {
        self.lines.taken.load(Ordering::SeqCst)
    }

    /// Every connection made so far goes dead, without a word. Those made after are fine.
    pub fn network_changes(&self) {
        self.lines
            .dead_below
            .store(self.connections(), Ordering::SeqCst);
    }
}

impl Drop for Front {
    fn drop(&mut self) {
        self.accepting.abort();
    }
}

/// One connection to the front, which goes silent when it is dead: nothing is read from
/// it or written to it from then on. Whatever waits on it waits for good; it is never
/// woken again.
struct Line {
    stream: TcpStream,
    number: u64,
    lines: Arc<Lines>,
}

impl Line {
    fn dead(&self) -> bool {
        self.number < self.lines.dead_below.load(Ordering::SeqCst)
    }
}

impl AsyncRead for Line {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        if self.dead() {
            return Poll::Pending;
        }
        Pin::new(&mut self.stream).poll_read(cx, buf)
    }
}

impl AsyncWrite for Line {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<io::Result<usize>> {
        if self.dead() {
            return Poll::Pending;
        }
        Pin::new(&mut self.stream).poll_write(cx, buf)
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        if self.dead() {
            return Poll::Pending;
        }
        Pin::new(&mut self.stream).poll_flush(cx)
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        if self.dead() {
            return Poll::Pending;
        }
        Pin::new(&mut self.stream).poll_shutdown(cx)
    }
}

/// What a request to the front becomes: the same request to the lab server.
#[derive(Clone)]
struct Forward {
    lab: String,
    /// The front's own address, which takes the lab server's where that names itself.
    own: String,
    http: reqwest::Client,
}

impl Forward {
    async fn pass(self, request: Request<Incoming>) -> Result<Response<Full<Bytes>>, Infallible> {
        let (parts, body) = request.into_parts();
        let body = body
            .collect()
            .await
            .map_or_else(|_| Bytes::new(), http_body_util::Collected::to_bytes);
        let path = parts
            .uri
            .path_and_query()
            .map_or("/", hyper::http::uri::PathAndQuery::as_str)
            .to_owned();
        let mut asked = self
            .http
            .request(parts.method, format!("{}{path}", self.lab))
            .body(body);
        for (name, value) in &parts.headers {
            // (The lab server's answer is to be read here, so not compressed.)
            if !matches!(name.as_str(), "host" | "content-length" | "accept-encoding") {
                asked = asked.header(name, value);
            }
        }
        let answer = match asked.send().await {
            Ok(answer) => answer,
            Err(error) => {
                let mut failed = Response::new(Full::new(Bytes::from(error.to_string())));
                *failed.status_mut() = hyper::StatusCode::BAD_GATEWAY;
                return Ok(failed);
            }
        };
        let (status, headers) = (answer.status(), answer.headers().clone());
        let mut body = answer.bytes().await.unwrap_or_default();
        if names_homeserver(&path) {
            body = self.own_address(body);
        }
        let mut response = Response::new(Full::new(body));
        *response.status_mut() = status;
        for (name, value) in &headers {
            // What belongs to one HTTP/1.1 connection has no place in HTTP/2.
            let per_connection = [
                "connection",
                "keep-alive",
                "transfer-encoding",
                "upgrade",
                "content-length",
            ];
            if !per_connection.contains(&name.as_str()) {
                response.headers_mut().append(name, value.clone());
            }
        }
        Ok(response)
    }

    /// A homeserver names its own address in `/.well-known/matrix/client` and, some of
    /// them, when a client signs in. A client that reads it goes there from then on: around
    /// the front. So the front's address takes that place (as in `scripts/lab-proxy.py`).
    fn own_address(&self, body: Bytes) -> Bytes {
        let Ok(mut answer) = serde_json::from_slice::<serde_json::Value>(&body) else {
            return body;
        };
        // (Signing in wraps it in "well_known".)
        let at = if answer.get("well_known").is_some() {
            "/well_known/m.homeserver/base_url"
        } else {
            "/m.homeserver/base_url"
        };
        let Some(base_url) = answer.pointer_mut(at) else {
            return body;
        };
        *base_url = serde_json::Value::String(self.own.clone());
        Bytes::from(serde_json::to_vec(&answer).expect("JSON"))
    }
}

fn names_homeserver(path: &str) -> bool {
    let path = path.split('?').next().unwrap_or_default();
    path.starts_with("/.well-known/matrix/client")
        || (path.starts_with("/_matrix/client/") && path.ends_with("/login"))
}
