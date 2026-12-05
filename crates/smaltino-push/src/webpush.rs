//! Web Push, for smaltino in a browser with no tab open: what the gateway hands a browser's push
//! service, encrypted for that browser alone ([RFC 8291](https://www.rfc-editor.org/rfc/rfc8291)),
//! and signed as this gateway's ([VAPID, RFC 8292](https://www.rfc-editor.org/rfc/rfc8292)),
//! so that the push service passes on only what comes from here.
//!
//! The browser gave, when it subscribed: its push service's address (`endpoint`), its public
//! key (`p256dh`, the pusher's push key) and a secret (`auth`). Only the browser can read what
//! is sent: neither the push service (Google's, Mozilla's, Apple's) nor anyone on the way.

use std::time::{SystemTime, UNIX_EPOCH};

use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use ring::{
    aead, agreement, hkdf,
    rand::{SecureRandom, SystemRandom},
    signature::{self, EcdsaKeyPair, KeyPair},
};
use serde_json::json;

/// The key this gateway signs with, which browsers are given when they subscribe.
pub struct Vapid {
    key: EcdsaKeyPair,
    /// Its public half, uncompressed, in base64url: what a browser's `applicationServerKey` is.
    public: String,
    /// Who sends, as the push services ask to know: an address of the app, not of a person.
    subject: String,
}

impl Vapid {
    /// A new key, as PKCS#8, to be kept and given to [`Vapid::from_pkcs8`] from then on.
    pub fn generate() -> Result<Vec<u8>, String> {
        EcdsaKeyPair::generate_pkcs8(
            &signature::ECDSA_P256_SHA256_FIXED_SIGNING,
            &SystemRandom::new(),
        )
        .map(|der| der.as_ref().to_vec())
        .map_err(|e| format!("no key made: {e}"))
    }

    /// The key kept, and the subject to sign as.
    pub fn from_pkcs8(der: &[u8], subject: &str) -> Result<Self, String> {
        let key = EcdsaKeyPair::from_pkcs8(
            &signature::ECDSA_P256_SHA256_FIXED_SIGNING,
            der,
            &SystemRandom::new(),
        )
        .map_err(|e| format!("not an ECDSA P-256 key in PKCS#8: {e}"))?;
        let public = URL_SAFE_NO_PAD.encode(key.public_key().as_ref());
        Ok(Self {
            key,
            public,
            subject: subject.to_owned(),
        })
    }

    /// The public key, in base64url, for browsers.
    pub fn public(&self) -> &str {
        &self.public
    }

    /// What goes in the `Authorization` header of a message to the push service at
    /// `endpoint`: a token signed for its origin, for twelve hours.
    pub fn authorization(&self, endpoint: &str) -> Result<String, String> {
        let audience = origin(endpoint).ok_or("the endpoint is no https address")?;
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_secs());
        let claims = json!({ "aud": audience, "exp": now + 12 * 3600, "sub": self.subject });
        let unsigned = format!(
            "{}.{}",
            URL_SAFE_NO_PAD.encode(br#"{"typ":"JWT","alg":"ES256"}"#),
            URL_SAFE_NO_PAD.encode(claims.to_string()),
        );
        let signed = self
            .key
            .sign(&SystemRandom::new(), unsigned.as_bytes())
            .map_err(|e| format!("signing failed: {e}"))?;
        Ok(format!(
            "vapid t={unsigned}.{}, k={}",
            URL_SAFE_NO_PAD.encode(signed.as_ref()),
            self.public
        ))
    }
}

/// The origin of an https address: `https://host[:port]`.
fn origin(address: &str) -> Option<String> {
    let rest = address
        .strip_prefix("https://")
        .or_else(|| address.strip_prefix("http://"))?;
    let host = rest.split('/').next().filter(|host| !host.is_empty())?;
    let scheme = if address.starts_with("https://") {
        "https"
    } else {
        "http"
    };
    Some(format!("{scheme}://{host}"))
}

/// The length of what HKDF is to give, as `ring` wants it said.
struct Length(usize);

impl hkdf::KeyType for Length {
    fn len(&self) -> usize {
        self.0
    }
}

fn expand(prk: &hkdf::Prk, info: &[u8], length: usize) -> Result<Vec<u8>, String> {
    let mut out = vec![0; length];
    prk.expand(&[info], Length(length))
        .and_then(|okm| okm.fill(&mut out))
        .map_err(|_| "key derivation failed".to_owned())?;
    Ok(out)
}

/// The size of the one record a message is sent as.
const RECORD: u32 = 4096;

/// `plaintext` encrypted for the browser whose public key is `ua_public` (65 bytes,
/// uncompressed) and whose secret is `auth` (16 bytes): the body of a Web Push message, in
/// the `aes128gcm` content coding (RFC 8188, RFC 8291).
pub fn encrypt(ua_public: &[u8], auth: &[u8], plaintext: &[u8]) -> Result<Vec<u8>, String> {
    if ua_public.len() != 65 || auth.len() != 16 {
        return Err("not a browser's key and secret".into());
    }
    let rng = SystemRandom::new();
    let own = agreement::EphemeralPrivateKey::generate(&agreement::ECDH_P256, &rng)
        .map_err(|_| "no key made".to_owned())?;
    let own_public = own
        .compute_public_key()
        .map_err(|_| "no public key".to_owned())?
        .as_ref()
        .to_vec();
    let theirs = agreement::UnparsedPublicKey::new(&agreement::ECDH_P256, ua_public);
    let shared = agreement::agree_ephemeral(own, &theirs, <[u8]>::to_vec)
        .map_err(|_| "the browser's key is no key".to_owned())?;
    // The input key, from the shared secret and the browser's secret (RFC 8291, 3.4).
    let prk_key = hkdf::Salt::new(hkdf::HKDF_SHA256, auth).extract(&shared);
    let mut key_info = b"WebPush: info\0".to_vec();
    key_info.extend_from_slice(ua_public);
    key_info.extend_from_slice(&own_public);
    let ikm = expand(&prk_key, &key_info, 32)?;
    // The content's key and nonce, with a salt of its own (RFC 8188, 2.2 and 2.3).
    let mut salt = [0u8; 16];
    rng.fill(&mut salt).map_err(|_| "no salt".to_owned())?;
    let prk = hkdf::Salt::new(hkdf::HKDF_SHA256, &salt).extract(&ikm);
    let cek = expand(&prk, b"Content-Encoding: aes128gcm\0", 16)?;
    let nonce = expand(&prk, b"Content-Encoding: nonce\0", 12)?;
    let key = aead::LessSafeKey::new(
        aead::UnboundKey::new(&aead::AES_128_GCM, &cek).map_err(|_| "no content key".to_owned())?,
    );
    // One record, the last: the text, then the delimiter that says so.
    let mut record = plaintext.to_vec();
    record.push(2);
    if record.len() + 16 > RECORD as usize {
        return Err("too much to send in one message".into());
    }
    key.seal_in_place_append_tag(
        aead::Nonce::try_assume_unique_for_key(&nonce).map_err(|_| "no nonce".to_owned())?,
        aead::Aad::empty(),
        &mut record,
    )
    .map_err(|_| "encryption failed".to_owned())?;
    // The header: the salt, the record size, and the gateway's public key, which the browser
    // needs to derive the same keys.
    let mut body = salt.to_vec();
    body.extend_from_slice(&RECORD.to_be_bytes());
    body.push(u8::try_from(own_public.len()).unwrap_or(65));
    body.extend_from_slice(&own_public);
    body.extend_from_slice(&record);
    Ok(body)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_origin_is_the_scheme_and_host() {
        assert_eq!(
            origin("https://fcm.googleapis.com/fcm/send/abc").as_deref(),
            Some("https://fcm.googleapis.com")
        );
        assert_eq!(
            origin("http://127.0.0.1:9000/push/1").as_deref(),
            Some("http://127.0.0.1:9000")
        );
        assert_eq!(origin("ftp://x"), None);
    }

    #[test]
    fn a_key_is_made_kept_and_signs() {
        let der = Vapid::generate().unwrap();
        let vapid = Vapid::from_pkcs8(&der, "https://chat.example").unwrap();
        assert_eq!(URL_SAFE_NO_PAD.decode(vapid.public()).unwrap().len(), 65);
        let header = vapid.authorization("https://push.example/send/1").unwrap();
        assert!(
            header.starts_with("vapid t=") && header.ends_with(&format!(", k={}", vapid.public()))
        );
    }
}
