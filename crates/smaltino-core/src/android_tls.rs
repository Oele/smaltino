//! The check of a server's certificate on Android, with a second look at one answer.
//!
//! Android checks the certificate (through `rustls-platform-verifier`), and also asks
//! whether it was withdrawn. Certificates from Let's Encrypt, among others, no longer name
//! an online service for that question, only a list. Where Android does not get that list
//! (a phone on 2026-11-10 on two networks; in the emulator when the request for the list
//! is answered with something else) it says "Certificate does not specify OCSP responder",
//! and the verifier hands that on as "revoked", like every other failure of that step
//! (rustls/rustls-platform-verifier#221). Every server with such a certificate is then out
//! of reach.
//!
//! The verifier logs Android's own words before it answers. They tell the two cases
//! apart, so they are listened for ([`heard`], called by the bindings' logger):
//!
//! - Android could not ask (no responder named): the question of withdrawal stays open,
//!   and the certificate is checked here once more, against the roots this build carries
//!   and without the network: who signed it, for which name, until when. If that holds
//!   it is accepted, as it is by a browser on Android, which does not ask either.
//! - Anything else, such as a certificate that is on its issuer's list, or proof of
//!   withdrawal that the server itself supplied: refused, as before.

use std::{cell::RefCell, sync::Arc};

use rustls::{
    CertificateError, DigitallySignedStruct, Error, RootCertStore, SignatureScheme,
    client::{
        WebPkiServerVerifier,
        danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier},
    },
    pki_types::{CertificateDer, ServerName, UnixTime},
};

/// What Android says when it has nowhere to ask whether a certificate was withdrawn.
const COULD_NOT_ASK: &str = "Certificate does not specify OCSP responder";

thread_local! {
    /// What the verifier logged on this thread during the check that is under way.
    static SAID: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
}

/// To be called with every line the certificate verifier logs. It logs on the thread that
/// asked it, before it answers.
pub fn heard(line: &str) {
    SAID.with_borrow_mut(|said| {
        // Never more than a check's worth: nothing else empties it on other threads.
        if said.len() < 8 {
            said.push(line.to_owned());
        }
    });
}

#[derive(Debug)]
struct SecondLook {
    platform: rustls_platform_verifier::Verifier,
    carried: Arc<WebPkiServerVerifier>,
}

impl ServerCertVerifier for SecondLook {
    fn verify_server_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        intermediates: &[CertificateDer<'_>],
        server_name: &ServerName<'_>,
        ocsp_response: &[u8],
        now: UnixTime,
    ) -> Result<ServerCertVerified, Error> {
        SAID.with_borrow_mut(Vec::clear);
        let first = self.platform.verify_server_cert(
            end_entity,
            intermediates,
            server_name,
            ocsp_response,
            now,
        );
        let said = SAID.with_borrow_mut(std::mem::take);
        let could_not_ask = said.iter().any(|line| line.contains(COULD_NOT_ASK));
        match first {
            Err(Error::InvalidCertificate(CertificateError::Revoked))
                if could_not_ask && ocsp_response.is_empty() =>
            {
                tracing::warn!(
                    "Android could not ask whether the certificate of {server_name:?} was \
                     withdrawn; checking the rest of it here"
                );
                self.carried
                    .verify_server_cert(end_entity, intermediates, server_name, &[], now)
            }
            other => other,
        }
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, Error> {
        self.platform.verify_tls12_signature(message, cert, dss)
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, Error> {
        self.platform.verify_tls13_signature(message, cert, dss)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.platform.supported_verify_schemes()
    }
}

/// An HTTP client for the SDK that checks certificates as described above, for `http.rs`
/// to finish.
pub(crate) fn builder() -> Result<reqwest::ClientBuilder, String> {
    let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
    let roots = RootCertStore::from_iter(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
    let carried = WebPkiServerVerifier::builder_with_provider(Arc::new(roots), provider.clone())
        .build()
        .map_err(|e| e.to_string())?;
    let platform =
        rustls_platform_verifier::Verifier::new(provider.clone()).map_err(|e| e.to_string())?;
    let tls = rustls::ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .map_err(|e| e.to_string())?
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(SecondLook { platform, carried }))
        .with_no_client_auth();
    Ok(reqwest::Client::builder().tls_backend_preconfigured(tls))
}
